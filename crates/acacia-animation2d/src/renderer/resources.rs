//! GPU pipeline cache, texture/atlas upload bridge, and per-frame vertex/index
//! buffer upload for 2D skeletal draws.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, FilterMode, Resource, TextureColorSpace, TextureRef};
use acacia_ecs::{Active, World};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::{
    RenderPassTarget2D, SpriteAtlasTextures, SpriteNormalMapBindings, SpriteRenderResources, normal_bind_group_layout,
};
use acacia_rhi::{
    BufferDataLayout, BufferUsages, Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, TargetPipelines};
use bytemuck::cast_slice;

use crate::renderer::batch::{SkeletonPreparedFrame2D, SkeletonTextureBinding2D};
use crate::renderer::component::SkeletonRenderer;
use crate::renderer::pipeline::{SkeletonPipelineKey2D, compile_skeleton_shader, create_skeleton_pipeline};
use crate::skeletal_animator::Animator2D;
use crate::skeleton::{CustomSkinTable2D, ResolvedAttachment2D, SlotBlendMode};

/// Cached GPU layouts, fallback normal texture, and [`TargetPipelines`] for 2D
/// skeletal rendering.
pub struct SkeletonRenderResources2D {
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    pub normal_bgl: acacia_gpu::api::BindGroupLayout,
    pub nearest_sampler: acacia_gpu::api::Sampler,
    pub linear_sampler: acacia_gpu::api::Sampler,
    pub default_normal_texture: GpuTextureId,
    pipelines: Mutex<TargetPipelines<SkeletonPipelineKey2D, acacia_gpu::api::RenderPipeline>>,
    normal_bind_groups: Mutex<HashMap<(GpuTextureId, FilterMode), acacia_gpu::api::BindGroup>>,
}

impl Resource for SkeletonRenderResources2D {}

impl SkeletonRenderResources2D {
    pub fn new(
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        sprite_resources: &SpriteRenderResources,
    ) -> Result<Self, GpuError> {
        let normal_bgl = normal_bind_group_layout(gpu)?;
        let default_normal_texture = create_neutral_normal_texture(gpu, textures)?;
        Ok(Self {
            view_bgl: sprite_resources.view_bgl.clone(),
            atlas_bgl: sprite_resources.atlas_bgl.clone(),
            normal_bgl,
            nearest_sampler: sprite_resources.nearest_sampler.clone(),
            linear_sampler: sprite_resources.linear_sampler.clone(),
            default_normal_texture,
            pipelines: Mutex::default(),
            normal_bind_groups: Mutex::default(),
        })
    }

    pub fn matches(&self, sprite_resources: &SpriteRenderResources) -> bool {
        self.view_bgl == sprite_resources.view_bgl && self.atlas_bgl == sprite_resources.atlas_bgl
    }

    pub fn sampler(&self, filter_mode: FilterMode) -> &acacia_gpu::api::Sampler {
        match filter_mode {
            FilterMode::Nearest => &self.nearest_sampler,
            FilterMode::Linear => &self.linear_sampler,
        }
    }

    pub fn normal_bind_group(
        &self,
        gpu: &GpuDevice,
        normal_texture: GpuTextureId,
        filter_mode: FilterMode,
        normal_view: &acacia_gpu::api::TextureView,
    ) -> Result<acacia_gpu::api::BindGroup, GpuError> {
        let key = (normal_texture, filter_mode);
        let mut cache = self
            .normal_bind_groups
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(bg) = cache.get(&key) {
            return Ok(bg.clone());
        }
        let bg = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.animation2d.normal_bg"),
            layout: &self.normal_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(normal_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(self.sampler(filter_mode)),
                },
            ],
        })?;
        cache.insert(key, bg.clone());
        Ok(bg)
    }

    pub fn pipeline_for(
        &self,
        gpu: &GpuDevice,
        shaders: Option<&ShaderLibrary>,
        key: SkeletonPipelineKey2D,
    ) -> Option<acacia_gpu::api::RenderPipeline> {
        let mut cache = self.pipelines.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.get_or_build(
            key,
            || {
                let shaders = shaders.ok_or(GpuError::PipelineNotReady)?;
                let shader = compile_skeleton_shader(gpu, shaders, key.target, key.premultiplied_alpha)?;
                create_skeleton_pipeline(gpu, &shader, &self.view_bgl, &self.atlas_bgl, &self.normal_bgl, key)
                    .map_err(ShaderError::from)
            },
            |error| {
                tracing::error!(%error, ?key, "failed to build 2D skeletal render pipeline");
            },
        )
    }
}

fn create_neutral_normal_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> Result<GpuTextureId, GpuError> {
    let extent = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            extent,
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("acacia.animation2d.default_normal"),
    );
    textures.write(
        gpu,
        handle,
        &[128u8, 128, 255, 255],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        extent,
    )?;
    Ok(handle)
}

/// Residency cache for `TextureRef` overrides on [`SkeletonRenderer`] entities.
///
/// Imported asset `TextureRef`s allocate an owned [`GpuTextureId`] in
/// [`TextureStore`] via `acacia_render::texture_resolve::resolve_sampled`; this
/// resource keeps them resident while referenced and destroys them when no
/// active [`SkeletonRenderer`] uses them anymore. Runtime and render-target
/// `TextureRef`s remain owned by their respective registries and are never
/// destroyed here.
#[derive(Debug, Default)]
pub struct SkeletonTextureCache2D {
    asset_overrides: HashMap<AssetId, (Option<Handle<Texture>>, GpuTextureId)>,
    frame_resolved: HashMap<TextureRef, GpuTextureId>,
}

impl Resource for SkeletonTextureCache2D {}

impl SkeletonTextureCache2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, texture_ref: TextureRef) -> Option<GpuTextureId> {
        self.frame_resolved.get(&texture_ref).copied()
    }
}

/// One GPU-uploaded skeletal draw ready for `RenderPass` submission.
pub struct SkeletonGpuDraw2D {
    pub sort_key: u128,
    pub blend_mode: SlotBlendMode,
    pub premultiplied_alpha: bool,
    pub atlas_bind_group: acacia_gpu::api::BindGroup,
    pub normal_bind_group: acacia_gpu::api::BindGroup,
    pub index_offset: u32,
    pub index_count: u32,
    pub base_vertex: i32,
}

/// Per-frame GPU buffers and resolved bind groups for 2D skeletal draws.
#[derive(Default)]
pub struct SkeletonGpuFrame2D {
    pub vertex_buffer: Option<acacia_gpu::api::Buffer>,
    pub index_buffer: Option<acacia_gpu::api::Buffer>,
    pub draws: Vec<SkeletonGpuDraw2D>,
}

impl Resource for SkeletonGpuFrame2D {}

impl SkeletonGpuFrame2D {
    pub const fn new() -> Self {
        Self {
            vertex_buffer: None,
            index_buffer: None,
            draws: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.vertex_buffer = None;
        self.index_buffer = None;
        self.draws.clear();
    }
}

/// `Phase::PreRender` system: lazily initializes or refreshes
/// [`SkeletonRenderResources2D`] and uploads any pending skeleton sprite atlases,
/// normal maps, and `TextureRef` overrides.
pub fn prepare_skeleton_render_resources_system(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<ShaderVariantCache>().is_none()
    {
        return;
    }
    let needs_rebuild = {
        let Some(sprite_res) = world.get_resource::<SpriteRenderResources>() else {
            return;
        };
        match world.get_resource::<SkeletonRenderResources2D>() {
            Some(existing) => !existing.matches(&sprite_res),
            None => true,
        }
    };
    if needs_rebuild {
        let old_default = world
            .remove_resource::<SkeletonRenderResources2D>()
            .map(|old| old.default_normal_texture);
        let Some(mut textures) = world.remove_resource::<TextureStore>() else {
            return;
        };
        if let Some(old_tex) = old_default {
            let _ = textures.destroy(old_tex);
        }
        let created = {
            let gpu = world.get_resource::<GpuDevice>().expect("checked GpuDevice");
            let sprite_res = world
                .get_resource::<SpriteRenderResources>()
                .expect("checked SpriteRenderResources");
            SkeletonRenderResources2D::new(&gpu, &mut textures, &sprite_res)
        };
        world.insert_resource(textures);
        match created {
            Ok(res) => world.insert_resource(res),
            Err(error) => {
                tracing::error!(%error, "failed to initialize 2D skeletal render resources");
                return;
            }
        }
    }

    upload_skeleton_textures(world);
}

fn canonical_handle<T: acacia_core::Asset + 'static>(server: Option<&AssetServer>, handle: &Handle<T>) -> Handle<T> {
    if handle.get().is_some() {
        return handle.clone();
    }
    match server {
        Some(srv) => srv
            .get_handle::<T>(handle.id())
            .unwrap_or_else(|| srv.load::<T>(handle.id())),
        None => handle.clone(),
    }
}

fn upload_skeleton_textures(world: &mut World) {
    let mut pending_atlases: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    let mut pending_normals: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    let mut active_overrides: Vec<TextureRef> = Vec::new();
    let mut active_asset_override_ids: HashSet<AssetId> = HashSet::new();

    {
        let server = world.get_resource::<AssetServer>();
        let custom_skins = world.get_resource::<CustomSkinTable2D>();
        let atlas_cache = world.get_resource::<SpriteAtlasTextures>();
        let normal_cache = world.get_resource::<SpriteNormalMapBindings>();

        world.query_each::<(&Animator2D, &SkeletonRenderer), Active, ()>(|(animator, renderer)| {
            if !renderer.is_visible() {
                return;
            }
            if !renderer.texture_override.is_nil() {
                if !active_overrides.contains(&renderer.texture_override) {
                    active_overrides.push(renderer.texture_override);
                }
                if let TextureRefParts::Asset(id) = texture_ref_parts(renderer.texture_override) {
                    active_asset_override_ids.insert(id);
                }
                return;
            }
            let skel_handle = canonical_handle(server.as_deref(), animator.skeleton());
            let Some(skeleton) = skel_handle.get() else {
                return;
            };
            let skin_arc = if animator.skin().id() != AssetId::NIL {
                canonical_handle(server.as_deref(), animator.skin()).get()
            } else {
                None
            };
            let custom_skin = custom_skins
                .as_deref()
                .and_then(|table| table.get(animator.custom_skin()));

            let mut queue_sprite = |sprite_handle: &Handle<acacia_render2d::Sprite>| {
                if sprite_handle.id() == AssetId::NIL {
                    return;
                }
                let Some(sprite) = canonical_handle(server.as_deref(), sprite_handle).get() else {
                    return;
                };
                let atlas_id = sprite.atlas().id();
                if atlas_id != AssetId::NIL
                    && !atlas_cache.as_deref().is_some_and(|c| c.contains(atlas_id))
                    && !pending_atlases.iter().any(|(id, _)| *id == atlas_id)
                    && let Some(atlas) = canonical_handle(server.as_deref(), sprite.atlas()).get()
                    && acacia_render2d::engine::atlas_gpu_texture(&atlas).is_none()
                    && let Some(tex_handle) = acacia_render2d::engine::atlas_texture(&atlas)
                    && tex_handle.id() != AssetId::NIL
                    && let Some(image) = canonical_handle(server.as_deref(), tex_handle).get()
                {
                    pending_atlases.push((atlas_id, image));
                }
                if let Some(norm_handle) = acacia_render2d::engine::sprite_normal_map(&sprite)
                    && norm_handle.id() != AssetId::NIL
                    && !normal_cache
                        .as_deref()
                        .is_some_and(|c| c.get(norm_handle.id()).is_some())
                    && !pending_normals.iter().any(|(id, _)| *id == norm_handle.id())
                    && let Some(image) = canonical_handle(server.as_deref(), norm_handle).get()
                {
                    pending_normals.push((norm_handle.id(), image));
                }
            };

            let mut scan_attachment = |att: &ResolvedAttachment2D| match att {
                ResolvedAttachment2D::Region {
                    sprite,
                    sequence_frames,
                    ..
                }
                | ResolvedAttachment2D::Mesh {
                    sprite,
                    sequence_frames,
                    ..
                } => {
                    queue_sprite(sprite);
                    for frame in sequence_frames {
                        queue_sprite(frame);
                    }
                }
                _ => {}
            };

            for entry in skeleton.default_skin().entries() {
                scan_attachment(&entry.attachment);
            }
            if let Some(skin) = skin_arc.as_deref() {
                for entry in skin.entries() {
                    scan_attachment(&entry.attachment);
                }
            }
            if let Some(custom) = custom_skin {
                for slot_idx in 0..(skeleton.slots().len() as u16) {
                    if let Some(att_name) = animator
                        .pose()
                        .slot(slot_idx)
                        .and_then(|s| s.attachment.as_deref())
                        .or_else(|| skeleton.slots()[usize::from(slot_idx)].attachment.as_deref())
                        && let Some(att) = custom.attachment(slot_idx, att_name)
                    {
                        scan_attachment(att);
                    }
                }
            }
        });
    }

    if !pending_atlases.is_empty() || !pending_normals.is_empty() {
        if world.get_resource::<SpriteAtlasTextures>().is_none() {
            world.insert_resource(SpriteAtlasTextures::new());
        }
        if world.get_resource::<SpriteNormalMapBindings>().is_none() {
            world.insert_resource(SpriteNormalMapBindings::new());
        }
        let gpu = world.remove_resource::<GpuDevice>().expect("checked GpuDevice");
        let mut textures = world.remove_resource::<TextureStore>().expect("checked TextureStore");
        let mut atlas_cache = world
            .remove_resource::<SpriteAtlasTextures>()
            .expect("inserted SpriteAtlasTextures");
        let mut normal_cache = world
            .remove_resource::<SpriteNormalMapBindings>()
            .expect("inserted SpriteNormalMapBindings");

        for (atlas_id, image) in pending_atlases {
            if let Some(id) = acacia_render2d::atlas_upload::upload_image(&gpu, &mut textures, &image) {
                atlas_cache.insert(atlas_id, id);
            }
        }
        for (norm_id, image) in pending_normals {
            if let Some(id) = acacia_render2d::atlas_upload::upload_normal_image(&gpu, &mut textures, &image) {
                normal_cache.insert(norm_id, id);
            }
        }

        world.insert_resource(gpu);
        world.insert_resource(textures);
        world.insert_resource(atlas_cache);
        world.insert_resource(normal_cache);
    }

    let mut override_cache = world.remove_resource::<SkeletonTextureCache2D>().unwrap_or_default();
    override_cache.frame_resolved.clear();

    let stale_asset_ids: Vec<AssetId> = override_cache
        .asset_overrides
        .keys()
        .copied()
        .filter(|id| !active_asset_override_ids.contains(id))
        .collect();
    if !stale_asset_ids.is_empty()
        && let Some(mut textures) = world.get_resource_mut::<TextureStore>()
    {
        for id in stale_asset_ids {
            if let Some((_, gpu_id)) = override_cache.asset_overrides.remove(&id) {
                let _ = textures.destroy(gpu_id);
            }
        }
    }

    for tex_ref in active_overrides {
        match texture_ref_parts(tex_ref) {
            TextureRefParts::Nil => {}
            TextureRefParts::Asset(id) => {
                if let Some(&(_, gpu_id)) = override_cache.asset_overrides.get(&id) {
                    override_cache.frame_resolved.insert(tex_ref, gpu_id);
                    continue;
                }
                if let Ok(gpu_id) = acacia_render::resolve_sampled(world, tex_ref, TextureColorSpace::Srgb) {
                    let keep_handle = world
                        .get_resource::<AssetServer>()
                        .and_then(|srv| acacia_render::texture_asset_handle(&srv, id).ok());
                    override_cache.asset_overrides.insert(id, (keep_handle, gpu_id));
                    override_cache.frame_resolved.insert(tex_ref, gpu_id);
                }
            }
            TextureRefParts::RenderAsset(_) | TextureRefParts::Runtime(_) | TextureRefParts::Render(_) => {
                if let Ok(gpu_id) = acacia_render::resolve_sampled(world, tex_ref, TextureColorSpace::Srgb) {
                    override_cache.frame_resolved.insert(tex_ref, gpu_id);
                }
            }
        }
    }

    world.insert_resource(override_cache);
}

/// Uploads [`SkeletonPreparedFrame2D`] geometry to GPU vertex/index buffers and
/// resolves bind groups into [`SkeletonGpuFrame2D`].
pub fn upload_skeleton_gpu_frame_system(world: &mut World) {
    let mut gpu_frame = world.remove_resource::<SkeletonGpuFrame2D>().unwrap_or_default();
    gpu_frame.clear();

    let (Some(gpu), Some(textures), Some(sprite_res), Some(skel_res), Some(prepared)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<TextureStore>(),
        world.get_resource::<SpriteRenderResources>(),
        world.get_resource::<SkeletonRenderResources2D>(),
        world.get_resource::<SkeletonPreparedFrame2D>(),
    ) else {
        world.insert_resource(gpu_frame);
        return;
    };

    if prepared.draws.is_empty() || prepared.vertices.is_empty() || prepared.indices.is_empty() {
        drop((gpu, textures, sprite_res, skel_res, prepared));
        world.insert_resource(gpu_frame);
        return;
    }

    let Ok(vb) = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
        label: Some("acacia.animation2d.skeleton_vb"),
        contents: cast_slice(&prepared.vertices),
        usage: BufferUsages::VERTEX,
    }) else {
        drop((gpu, textures, sprite_res, skel_res, prepared));
        world.insert_resource(gpu_frame);
        return;
    };

    // wgpu requires buffer sizes / writes to be multiples of 4 bytes (COPY_BUFFER_ALIGNMENT);
    // pad an odd `u16` index slice by one trailing zero so `create_buffer_init` always aligns.
    let index_bytes_padded;
    let index_bytes: &[u8] = if prepared.indices.len().is_multiple_of(2) {
        cast_slice(&prepared.indices)
    } else {
        let mut padded = Vec::with_capacity(prepared.indices.len() + 1);
        padded.extend_from_slice(&prepared.indices);
        padded.push(0);
        index_bytes_padded = padded;
        cast_slice(&index_bytes_padded)
    };
    let Ok(ib) = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
        label: Some("acacia.animation2d.skeleton_ib"),
        contents: index_bytes,
        usage: BufferUsages::INDEX,
    }) else {
        drop((gpu, textures, sprite_res, skel_res, prepared));
        world.insert_resource(gpu_frame);
        return;
    };

    let Ok(default_normal_view) = textures.view(skel_res.default_normal_texture) else {
        drop((gpu, textures, sprite_res, skel_res, prepared));
        world.insert_resource(gpu_frame);
        return;
    };

    for draw in &prepared.draws {
        let Some(color_tex) = draw.texture.color_gpu_texture() else {
            continue;
        };
        let Ok(color_view) = textures.view(color_tex) else {
            continue;
        };
        let filter = draw.texture.filter_mode();
        let Ok(atlas_bg) = sprite_res.atlas_bind_group(&gpu, color_tex, filter, color_view) else {
            continue;
        };
        let (norm_tex, norm_view) = match draw.texture.normal_gpu_texture() {
            Some(nt) => match textures.view(nt) {
                Ok(view) => (nt, view),
                Err(_) => (skel_res.default_normal_texture, default_normal_view),
            },
            None => (skel_res.default_normal_texture, default_normal_view),
        };
        let Ok(normal_bg) = skel_res.normal_bind_group(&gpu, norm_tex, filter, norm_view) else {
            continue;
        };
        gpu_frame.draws.push(SkeletonGpuDraw2D {
            sort_key: draw.sort_key,
            blend_mode: draw.blend_mode,
            premultiplied_alpha: draw.premultiplied_alpha,
            atlas_bind_group: atlas_bg,
            normal_bind_group: normal_bg,
            index_offset: draw.index_offset,
            index_count: draw.index_count,
            base_vertex: draw.base_vertex,
        });
    }

    if !gpu_frame.draws.is_empty() {
        gpu_frame.vertex_buffer = Some(vb);
        gpu_frame.index_buffer = Some(ib);
    }

    drop((gpu, textures, sprite_res, skel_res, prepared));
    world.insert_resource(gpu_frame);
}

#[allow(dead_code)]
fn _assert_target_send_sync(_: RenderPassTarget2D, _: SkeletonTextureBinding2D) {}
