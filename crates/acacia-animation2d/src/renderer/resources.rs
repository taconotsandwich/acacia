//! GPU pipeline cache, texture/atlas upload bridge, and per-frame vertex/index
//! buffer upload for 2D skeletal draws.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, Entity, FilterMode, Resource, TextureColorSpace, TextureRef};
use acacia_ecs::{Active, World};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::{AssetEvent, AssetServer, Handle};
use acacia_render2d::{SpriteAtlasTextures, SpriteNormalMapBindings, SpriteRenderResources, normal_bind_group_layout};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, Extent3d, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, TargetPipelines};
use bytemuck::cast_slice;

use crate::renderer::batch::{SkeletonPreparedFrame2D, SkeletonVertex2D};
use crate::renderer::component::SkeletonRenderer;
use crate::renderer::pipeline::{SkeletonPipelineKey2D, compile_skeleton_shader, create_skeleton_pipeline};
use crate::skeletal_animator::Animator2D;
use crate::skeleton::{
    ResolvedAttachment2D, ResolvedSkinEntry2D, RuntimeSkinHandle2D, RuntimeSkinTable2D, SlotBlendMode,
};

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
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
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

const MAX_CACHED_RESIDENT_SKINS: usize = 256;

#[derive(Debug, Default, Clone)]
struct ResidentSkinTextures {
    #[cfg(test)]
    atlas_ids: Vec<AssetId>,
    uploaded_atlas_ids: Vec<AssetId>,
    normal_ids: Vec<AssetId>,
}

impl ResidentSkinTextures {
    fn is_still_resident(
        &self,
        atlas_cache: Option<&SpriteAtlasTextures>,
        normal_cache: Option<&SpriteNormalMapBindings>,
    ) -> bool {
        self.uploaded_atlas_ids
            .iter()
            .all(|&id| atlas_cache.is_some_and(|c| c.contains(id)))
            && self
                .normal_ids
                .iter()
                .all(|&id| normal_cache.is_some_and(|c| c.get(id).is_some()))
    }
}

/// Residency cache for skeleton/skin sprite atlases, normal maps, and
/// `TextureRef` overrides on [`SkeletonRenderer`] entities.
///
/// Each loaded `Skeleton2D` default skin, `Skin2D`, and `RuntimeSkinData2D`
/// revision is scanned once for pending atlas/normal uploads and not walked
/// again while its referenced textures remain resident, clearing on
/// [`AssetEvent::Reloaded`], [`AssetEvent::Unloaded`], or
/// [`AssetEvent::Removed`]. Imported asset `TextureRef` overrides stay resident
/// while referenced and release from [`TextureStore`] when no active
/// [`SkeletonRenderer`] uses them anymore.
#[derive(Debug, Default)]
pub struct SkeletonTextureCache2D {
    asset_overrides: HashMap<AssetId, (Option<Handle<Texture>>, GpuTextureId)>,
    frame_resolved: HashMap<TextureRef, GpuTextureId>,
    resident_skeletons: HashMap<AssetId, ResidentSkinTextures>,
    resident_skins: HashMap<AssetId, ResidentSkinTextures>,
    resident_runtime_skins: HashMap<(RuntimeSkinHandle2D, u64), ResidentSkinTextures>,
    frame_checked_skeletons: HashSet<AssetId>,
    frame_checked_skins: HashSet<AssetId>,
    frame_checked_runtime_skins: HashSet<(RuntimeSkinHandle2D, u64)>,
    last_frame_attachment_scans: usize,
    total_attachment_scans: u64,
}

impl Resource for SkeletonTextureCache2D {}

impl SkeletonTextureCache2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, texture_ref: TextureRef) -> Option<GpuTextureId> {
        self.frame_resolved.get(&texture_ref).copied()
    }

    pub const fn last_frame_attachment_scans(&self) -> usize {
        self.last_frame_attachment_scans
    }

    pub const fn total_attachment_scans(&self) -> u64 {
        self.total_attachment_scans
    }

    pub fn resident_skeleton_count(&self) -> usize {
        self.resident_skeletons.len()
    }

    pub fn resident_skin_count(&self) -> usize {
        self.resident_skins.len()
    }

    #[cfg(test)]
    pub(crate) fn skeleton_atlas_ids(&self, skeleton_id: AssetId) -> Option<&[AssetId]> {
        self.resident_skeletons
            .get(&skeleton_id)
            .map(|res| res.atlas_ids.as_slice())
    }
}

/// One GPU-uploaded skeletal draw ready for `RenderPass` submission.
pub struct SkeletonGpuDraw2D {
    pub entity: Entity,
    pub sort_key: u128,
    pub blend_mode: SlotBlendMode,
    pub premultiplied_alpha: bool,
    pub atlas_bind_group: acacia_gpu::api::BindGroup,
    pub normal_bind_group: acacia_gpu::api::BindGroup,
    pub index_offset: u32,
    pub index_count: u32,
    pub base_vertex: i32,
}

/// Persistent GPU vertex/index buffers and per-frame resolved bind groups for
/// 2D skeletal draws. Buffers grow via [`acacia_gpu::grow_capacity_pow2`] and
/// are updated in place via `write_buffer`.
#[derive(Default)]
pub struct SkeletonGpuFrame2D {
    pub vertex_buffer: Option<acacia_gpu::api::Buffer>,
    vertex_capacity: usize,
    pub index_buffer: Option<acacia_gpu::api::Buffer>,
    index_capacity: usize,
    pub draws: Vec<SkeletonGpuDraw2D>,
    vertex_buffer_reallocations: u64,
    index_buffer_reallocations: u64,
    vertex_uploads: u64,
    index_uploads: u64,
}

impl Resource for SkeletonGpuFrame2D {}

impl SkeletonGpuFrame2D {
    pub const fn new() -> Self {
        Self {
            vertex_buffer: None,
            vertex_capacity: 0,
            index_buffer: None,
            index_capacity: 0,
            draws: Vec::new(),
            vertex_buffer_reallocations: 0,
            index_buffer_reallocations: 0,
            vertex_uploads: 0,
            index_uploads: 0,
        }
    }

    pub fn clear(&mut self) {
        self.draws.clear();
    }

    pub const fn vertex_capacity(&self) -> usize {
        self.vertex_capacity
    }

    pub const fn index_capacity(&self) -> usize {
        self.index_capacity
    }

    pub const fn vertex_buffer_reallocations(&self) -> u64 {
        self.vertex_buffer_reallocations
    }

    pub const fn index_buffer_reallocations(&self) -> u64 {
        self.index_buffer_reallocations
    }

    pub const fn vertex_uploads(&self) -> u64 {
        self.vertex_uploads
    }

    pub const fn index_uploads(&self) -> u64 {
        self.index_uploads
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

struct SkinUploadScanContext<'a> {
    server: Option<&'a AssetServer>,
    atlas_cache: Option<&'a SpriteAtlasTextures>,
    normal_cache: Option<&'a SpriteNormalMapBindings>,
    pending_atlases: &'a mut Vec<(AssetId, Arc<Texture>)>,
    pending_normals: &'a mut Vec<(AssetId, Arc<Texture>)>,
}

impl SkinUploadScanContext<'_> {
    fn queue_sprite(
        &mut self,
        sprite_handle: &Handle<acacia_render2d::Sprite>,
        resident: &mut ResidentSkinTextures,
    ) -> bool {
        if sprite_handle.id() == AssetId::NIL {
            return true;
        }
        let Some(sprite) = canonical_handle(self.server, sprite_handle).get() else {
            return false;
        };
        let mut all_loaded = true;
        let atlas_id = sprite.atlas().id();
        if atlas_id != AssetId::NIL {
            #[cfg(test)]
            if !resident.atlas_ids.contains(&atlas_id) {
                resident.atlas_ids.push(atlas_id);
            }
            if let Some(atlas) =
                canonical_handle(self.server, acacia_render2d::engine::sprite_atlas_handle(&sprite)).get()
            {
                if acacia_render2d::engine::atlas_gpu_texture(&atlas).is_none()
                    && let Some(tex_handle) = acacia_render2d::engine::atlas_texture(&atlas)
                    && tex_handle.id() != AssetId::NIL
                {
                    if !resident.uploaded_atlas_ids.contains(&atlas_id) {
                        resident.uploaded_atlas_ids.push(atlas_id);
                    }
                    if !self.atlas_cache.is_some_and(|c| c.contains(atlas_id)) {
                        if let Some(image) = canonical_handle(self.server, tex_handle).get() {
                            if !self.pending_atlases.iter().any(|(id, _)| *id == atlas_id) {
                                self.pending_atlases.push((atlas_id, image));
                            }
                        } else {
                            all_loaded = false;
                        }
                    }
                }
            } else {
                all_loaded = false;
            }
        }
        if let Some(norm_handle) = acacia_render2d::engine::sprite_normal_map(&sprite)
            && norm_handle.id() != AssetId::NIL
        {
            let norm_id = norm_handle.id();
            if !resident.normal_ids.contains(&norm_id) {
                resident.normal_ids.push(norm_id);
            }
            if !self.normal_cache.is_some_and(|c| c.get(norm_id).is_some()) {
                if let Some(image) = canonical_handle(self.server, norm_handle).get() {
                    if !self.pending_normals.iter().any(|(id, _)| *id == norm_id) {
                        self.pending_normals.push((norm_id, image));
                    }
                } else {
                    all_loaded = false;
                }
            }
        }
        all_loaded
    }

    fn scan_entries(&mut self, entries: &[ResolvedSkinEntry2D]) -> Option<ResidentSkinTextures> {
        let mut resident = ResidentSkinTextures::default();
        let mut all_loaded = true;
        for entry in entries {
            match &entry.attachment {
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
                    all_loaded &= self.queue_sprite(sprite, &mut resident);
                    for frame in sequence_frames {
                        all_loaded &= self.queue_sprite(frame, &mut resident);
                    }
                }
                _ => {}
            }
        }
        all_loaded.then_some(resident)
    }
}

pub(crate) fn upload_skeleton_textures(world: &mut World) {
    let mut tex_cache = world.remove_resource::<SkeletonTextureCache2D>().unwrap_or_default();
    if let Some(events) = world.read_events::<AssetEvent>()
        && events.iter().any(|event| {
            matches!(
                event,
                AssetEvent::Reloaded { .. } | AssetEvent::Unloaded { .. } | AssetEvent::Removed { .. }
            )
        })
    {
        tex_cache.resident_skeletons.clear();
        tex_cache.resident_skins.clear();
        tex_cache.resident_runtime_skins.clear();
    }
    tex_cache.frame_resolved.clear();
    tex_cache.frame_checked_skeletons.clear();
    tex_cache.frame_checked_skins.clear();
    tex_cache.frame_checked_runtime_skins.clear();
    tex_cache.last_frame_attachment_scans = 0;

    let mut pending_atlases: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    let mut pending_normals: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    let mut candidate_skeletons: Vec<(AssetId, ResidentSkinTextures)> = Vec::new();
    let mut candidate_skins: Vec<(AssetId, ResidentSkinTextures)> = Vec::new();
    let mut candidate_runtime_skins: Vec<((RuntimeSkinHandle2D, u64), ResidentSkinTextures)> = Vec::new();
    let mut active_overrides: Vec<TextureRef> = Vec::new();
    let mut active_asset_override_ids: HashSet<AssetId> = HashSet::new();

    {
        let server = world.get_resource::<AssetServer>();
        let runtime_skins = world.get_resource::<RuntimeSkinTable2D>();
        let atlas_cache = world.get_resource::<SpriteAtlasTextures>();
        let normal_cache = world.get_resource::<SpriteNormalMapBindings>();

        if let Some(table) = runtime_skins.as_deref() {
            tex_cache
                .resident_runtime_skins
                .retain(|&(handle, rev), _| table.get(handle).is_some_and(|c| c.revision() == rev));
        } else {
            tex_cache.resident_runtime_skins.clear();
        }

        let mut scan_ctx = SkinUploadScanContext {
            server: server.as_deref(),
            atlas_cache: atlas_cache.as_deref(),
            normal_cache: normal_cache.as_deref(),
            pending_atlases: &mut pending_atlases,
            pending_normals: &mut pending_normals,
        };

        world.query_each::<(&Animator2D, &SkeletonRenderer), Active, ()>(|(animator, renderer)| {
            if !renderer.is_visible() {
                return;
            }
            if !renderer.texture_override.is_nil() {
                if !active_overrides.contains(&renderer.texture_override) {
                    active_overrides.push(renderer.texture_override);
                }
                if let TextureRefParts::Texture(id) = texture_ref_parts(renderer.texture_override) {
                    active_asset_override_ids.insert(id);
                }
                return;
            }

            let skel_id = animator.skeleton().id();
            if skel_id == AssetId::NIL {
                return;
            }
            let Some(skeleton) = canonical_handle(scan_ctx.server, animator.skeleton()).get() else {
                return;
            };
            if tex_cache.frame_checked_skeletons.insert(skel_id) {
                let already_resident = tex_cache
                    .resident_skeletons
                    .get(&skel_id)
                    .is_some_and(|res| res.is_still_resident(scan_ctx.atlas_cache, scan_ctx.normal_cache));
                if !already_resident {
                    let entries = skeleton.default_skin().entries();
                    tex_cache.last_frame_attachment_scans += entries.len();
                    tex_cache.total_attachment_scans += entries.len() as u64;
                    if let Some(res) = scan_ctx.scan_entries(entries) {
                        candidate_skeletons.push((skel_id, res));
                    }
                }
            }

            let skin_id = animator.skin().id();
            if skin_id != AssetId::NIL
                && let Some(skin) = canonical_handle(scan_ctx.server, animator.skin()).get()
                && tex_cache.frame_checked_skins.insert(skin_id)
            {
                let already_resident = tex_cache
                    .resident_skins
                    .get(&skin_id)
                    .is_some_and(|res| res.is_still_resident(scan_ctx.atlas_cache, scan_ctx.normal_cache));
                if !already_resident {
                    let entries = skin.entries();
                    tex_cache.last_frame_attachment_scans += entries.len();
                    tex_cache.total_attachment_scans += entries.len() as u64;
                    if let Some(res) = scan_ctx.scan_entries(entries) {
                        candidate_skins.push((skin_id, res));
                    }
                }
            }

            let custom_handle = animator.runtime_skin();
            if custom_handle.is_valid()
                && let Some(custom) = runtime_skins.as_deref().and_then(|table| table.get(custom_handle))
            {
                let custom_key = (custom_handle, custom.revision());
                if tex_cache.frame_checked_runtime_skins.insert(custom_key) {
                    let already_resident = tex_cache
                        .resident_runtime_skins
                        .get(&custom_key)
                        .is_some_and(|res| res.is_still_resident(scan_ctx.atlas_cache, scan_ctx.normal_cache));
                    if !already_resident {
                        let entries = custom.entries();
                        tex_cache.last_frame_attachment_scans += entries.len();
                        tex_cache.total_attachment_scans += entries.len() as u64;
                        if let Some(res) = scan_ctx.scan_entries(entries) {
                            candidate_runtime_skins.push((custom_key, res));
                        }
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

    {
        let atlas_cache = world.get_resource::<SpriteAtlasTextures>();
        let normal_cache = world.get_resource::<SpriteNormalMapBindings>();
        for (key, res) in candidate_skeletons {
            if res.is_still_resident(atlas_cache.as_deref(), normal_cache.as_deref()) {
                tex_cache.resident_skeletons.insert(key, res);
            }
        }
        for (key, res) in candidate_skins {
            if res.is_still_resident(atlas_cache.as_deref(), normal_cache.as_deref()) {
                tex_cache.resident_skins.insert(key, res);
            }
        }
        for (key, res) in candidate_runtime_skins {
            if res.is_still_resident(atlas_cache.as_deref(), normal_cache.as_deref()) {
                tex_cache.resident_runtime_skins.insert(key, res);
            }
        }
    }

    if tex_cache.resident_skeletons.len() > MAX_CACHED_RESIDENT_SKINS {
        let seen = &tex_cache.frame_checked_skeletons;
        tex_cache.resident_skeletons.retain(|k, _| seen.contains(k));
    }
    if tex_cache.resident_skins.len() > MAX_CACHED_RESIDENT_SKINS {
        let seen = &tex_cache.frame_checked_skins;
        tex_cache.resident_skins.retain(|k, _| seen.contains(k));
    }

    resolve_texture_overrides(world, &mut tex_cache, active_overrides, &active_asset_override_ids);
    world.insert_resource(tex_cache);
}

fn resolve_texture_overrides(
    world: &mut World,
    tex_cache: &mut SkeletonTextureCache2D,
    active_overrides: Vec<TextureRef>,
    active_asset_override_ids: &HashSet<AssetId>,
) {
    let stale_asset_ids: Vec<AssetId> = tex_cache
        .asset_overrides
        .keys()
        .copied()
        .filter(|id| !active_asset_override_ids.contains(id))
        .collect();
    if !stale_asset_ids.is_empty()
        && let Some(mut textures) = world.get_resource_mut::<TextureStore>()
    {
        for id in stale_asset_ids {
            if let Some((_, gpu_id)) = tex_cache.asset_overrides.remove(&id) {
                let _ = textures.destroy(gpu_id);
            }
        }
    }

    for tex_ref in active_overrides {
        match texture_ref_parts(tex_ref) {
            TextureRefParts::Nil => {}
            TextureRefParts::Texture(id) => {
                if let Some(&(_, gpu_id)) = tex_cache.asset_overrides.get(&id) {
                    tex_cache.frame_resolved.insert(tex_ref, gpu_id);
                    continue;
                }
                if let Ok(gpu_id) = acacia_render::resolve_sampled(world, tex_ref, TextureColorSpace::Srgb) {
                    let keep_handle = world
                        .get_resource::<AssetServer>()
                        .and_then(|srv| acacia_render::texture_asset_handle(&srv, id).ok());
                    tex_cache.asset_overrides.insert(id, (keep_handle, gpu_id));
                    tex_cache.frame_resolved.insert(tex_ref, gpu_id);
                }
            }
            TextureRefParts::RenderTexture(_)
            | TextureRefParts::RuntimeTexture(_)
            | TextureRefParts::RuntimeRenderTexture(_) => {
                if let Ok(gpu_id) = acacia_render::resolve_sampled(world, tex_ref, TextureColorSpace::Srgb) {
                    tex_cache.frame_resolved.insert(tex_ref, gpu_id);
                }
            }
        }
    }
}

fn ensure_and_upload_skeleton_buffers(
    gpu: &GpuDevice,
    gpu_frame: &mut SkeletonGpuFrame2D,
    vertices: &[SkeletonVertex2D],
    indices: &[u16],
) -> bool {
    let required_verts = vertices.len();
    if gpu_frame.vertex_buffer.is_none() || gpu_frame.vertex_capacity < required_verts {
        let new_cap = acacia_gpu::grow_capacity_pow2(gpu_frame.vertex_capacity, required_verts, 64);
        let byte_size = (new_cap * std::mem::size_of::<SkeletonVertex2D>()) as u64;
        let Ok(vb) = gpu.create_buffer(&BufferDescriptor::labeled(
            "acacia.animation2d.skeleton_vb",
            byte_size,
            BufferUsages::VERTEX | BufferUsages::COPY_DST,
        )) else {
            return false;
        };
        gpu_frame.vertex_buffer = Some(vb);
        gpu_frame.vertex_capacity = new_cap;
        gpu_frame.vertex_buffer_reallocations += 1;
    }
    let Some(vb) = gpu_frame.vertex_buffer.as_ref() else {
        return false;
    };
    if gpu.write_buffer(vb, 0, cast_slice(vertices)).is_err() {
        return false;
    }
    gpu_frame.vertex_uploads += 1;

    // Keep index capacity and write sizes 4-byte aligned (`COPY_BUFFER_ALIGNMENT`).
    let aligned_indices = (indices.len() + 1) & !1;
    if gpu_frame.index_buffer.is_none() || gpu_frame.index_capacity < aligned_indices {
        let raw_cap = acacia_gpu::grow_capacity_pow2(gpu_frame.index_capacity, aligned_indices, 128);
        let new_cap = (raw_cap + 1) & !1;
        let byte_size = (new_cap * std::mem::size_of::<u16>()) as u64;
        let Ok(ib) = gpu.create_buffer(&BufferDescriptor::labeled(
            "acacia.animation2d.skeleton_ib",
            byte_size,
            BufferUsages::INDEX | BufferUsages::COPY_DST,
        )) else {
            return false;
        };
        gpu_frame.index_buffer = Some(ib);
        gpu_frame.index_capacity = new_cap;
        gpu_frame.index_buffer_reallocations += 1;
    }
    let Some(ib) = gpu_frame.index_buffer.as_ref() else {
        return false;
    };
    let even_len = indices.len() & !1;
    if even_len > 0 && gpu.write_buffer(ib, 0, cast_slice(&indices[..even_len])).is_err() {
        return false;
    }
    if even_len < indices.len() {
        let tail = [indices[even_len], 0u16];
        let offset = (even_len * std::mem::size_of::<u16>()) as u64;
        if gpu.write_buffer(ib, offset, cast_slice(&tail)).is_err() {
            return false;
        }
    }
    gpu_frame.index_uploads += 1;
    true
}

/// Uploads [`SkeletonPreparedFrame2D`] geometry into persistent GPU vertex/index
/// buffers and resolves bind groups into [`SkeletonGpuFrame2D`].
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

    if !ensure_and_upload_skeleton_buffers(&gpu, &mut gpu_frame, &prepared.vertices, &prepared.indices) {
        drop((gpu, textures, sprite_res, skel_res, prepared));
        world.insert_resource(gpu_frame);
        return;
    }

    let Ok(default_normal_view) = textures.view(skel_res.default_normal_texture) else {
        drop((gpu, textures, sprite_res, skel_res, prepared));
        world.insert_resource(gpu_frame);
        return;
    };

    struct CachedDrawBindings {
        color_tex: GpuTextureId,
        norm_tex: GpuTextureId,
        filter: FilterMode,
        atlas_bg: acacia_gpu::api::BindGroup,
        normal_bg: acacia_gpu::api::BindGroup,
    }
    let mut last_binding: Option<CachedDrawBindings> = None;

    for draw in &prepared.draws {
        let Some(color_tex) = draw.texture.color_gpu_texture() else {
            continue;
        };
        let filter = draw.texture.filter_mode();
        let requested_norm = draw.texture.normal_gpu_texture();
        let norm_key = requested_norm.unwrap_or(skel_res.default_normal_texture);

        let (atlas_bg, normal_bg) = if let Some(ref cached) = last_binding
            && cached.color_tex == color_tex
            && cached.norm_tex == norm_key
            && cached.filter == filter
        {
            (cached.atlas_bg.clone(), cached.normal_bg.clone())
        } else {
            let Ok(color_view) = textures.view(color_tex) else {
                continue;
            };
            let Ok(a_bg) = sprite_res.atlas_bind_group(&gpu, color_tex, filter, color_view) else {
                continue;
            };
            let (actual_norm_tex, norm_view) = match requested_norm {
                Some(nt) => match textures.view(nt) {
                    Ok(view) => (nt, view),
                    Err(_) => (skel_res.default_normal_texture, default_normal_view),
                },
                None => (skel_res.default_normal_texture, default_normal_view),
            };
            let Ok(n_bg) = skel_res.normal_bind_group(&gpu, actual_norm_tex, filter, norm_view) else {
                continue;
            };
            last_binding = Some(CachedDrawBindings {
                color_tex,
                norm_tex: actual_norm_tex,
                filter,
                atlas_bg: a_bg.clone(),
                normal_bg: n_bg.clone(),
            });
            (a_bg, n_bg)
        };

        gpu_frame.draws.push(SkeletonGpuDraw2D {
            entity: draw.entity,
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

    drop((gpu, textures, sprite_res, skel_res, prepared));
    world.insert_resource(gpu_frame);
}
