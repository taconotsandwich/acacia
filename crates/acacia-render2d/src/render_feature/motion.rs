use std::sync::{Mutex, PoisonError};

use acacia_ecs::World;
use acacia_gpu::api::{BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, RenderPass, RenderPipeline};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError, StreamedBuffer};
use acacia_render::camera::{CurrentRenderCameraOutput, CurrentRenderView};
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render::{CurrentViewHistory, RenderResources, engine::RhiRenderGraph};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, ShaderStages,
    TextureFormat, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use bytemuck::{Pod, Zeroable};

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::gpu_cull::SpriteGpuCullerResource;
use crate::gpu_table::SpriteGpuTable;
use crate::instance::SpriteInstance;
use crate::pipeline::{
    SpritePipelineDescriptor, SpriteTargetSpace, compile_sprite_bindless_shader, compile_sprite_shader,
    create_sprite_pipeline,
};
use crate::polygon_mesh::SpritePolygonMeshCache;
use crate::render_resources::SpriteRenderResources;
use crate::sprite_asset::SpriteAlphaEncoding;
use crate::view_uniform::SpriteViewBuffer;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MotionView {
    current: [[f32; 4]; 4],
    previous: [[f32; 4]; 4],
    flags: [u32; 4],
}

const _: () = assert!(std::mem::size_of::<MotionView>() == 144);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) depth: TextureFormat,
    pub(crate) samples: u32,
    pub(crate) bindless: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MotionTargetKey<L> {
    pub(crate) device: GpuDeviceId,
    pub(crate) target: Target,
    pub(crate) view_layout: L,
    pub(crate) atlas_layout: L,
}

#[derive(Default)]
pub(crate) enum MotionPipelineCache<K, G> {
    #[default]
    Empty,
    Pending(K),
    Ready {
        key: K,
        gpu: G,
    },
    Failed(K),
}

pub(crate) fn resolve_motion_gpu<'a, K, G>(
    cache: &'a mut MotionPipelineCache<K, G>,
    frame: &mut Option<u64>,
    key: K,
    build: impl FnOnce() -> Result<G, ShaderError>,
) -> Result<Option<&'a G>, ShaderError>
where
    K: PartialEq,
{
    let needs_build = match cache {
        MotionPipelineCache::Ready { key: existing, .. } => *existing != key,
        MotionPipelineCache::Failed(existing) => {
            if *existing == key {
                return Ok(None);
            }
            true
        }
        MotionPipelineCache::Empty | MotionPipelineCache::Pending(_) => true,
    };
    if needs_build {
        *frame = None;
        match build() {
            Ok(gpu) => *cache = MotionPipelineCache::Ready { key, gpu },
            Err(error) if error.is_pipeline_not_ready() => {
                *cache = MotionPipelineCache::Pending(key);
                return Ok(None);
            }
            Err(error) => {
                *cache = MotionPipelineCache::Failed(key);
                return Err(error);
            }
        }
    }
    match cache {
        MotionPipelineCache::Ready { gpu, .. } => Ok(Some(gpu)),
        _ => unreachable!("ready motion pipeline state set before return"),
    }
}

#[derive(Default)]
pub(crate) struct SpriteMotionState {
    pub(crate) frame: Option<u64>,
    gpu: MotionPipelineCache<MotionTargetKey<BindGroupLayout>, MotionGpu>,
    polygon_gpu: MotionPipelineCache<MotionTargetKey<BindGroupLayout>, MotionGpu>,
}

pub(crate) fn previous_vertex_layout() -> VertexBufferLayout {
    const ATTRIBUTES: &[VertexAttribute] = &[
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 0,
            shader_location: 9,
        },
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 12,
            shader_location: 10,
        },
        VertexAttribute {
            format: VertexFormat::Unorm16x2,
            offset: 32,
            shader_location: 11,
        },
    ];
    VertexBufferLayout::new(
        std::mem::size_of::<SpriteInstance>() as u64,
        VertexStepMode::Instance,
        ATTRIBUTES.to_vec(),
    )
}

pub(crate) fn build(graph: &mut RhiRenderGraph, world: &World, depth: Option<TextureFormat>, has_gpu_sprites: bool) {
    let Some(depth) = depth else {
        return;
    };
    let any_sprites = has_gpu_sprites
        || world
            .get_resource::<SpriteGpuTable>()
            .is_some_and(|table| table.live_count() > 0);
    if !graph.has_resource(MOTION)
        || !world
            .get_resource::<CurrentRenderCameraOutput>()
            .is_some_and(|output| output.motion_vectors)
        || !any_sprites
    {
        return;
    }
    graph.add_pass("world_sprite_motion", move |builder| {
        if has_gpu_sprites {
            builder.read_buffer(super::feature::WORLD_SPRITE_CULL_READY);
        }
        builder.read_depth("depth");
        let motion_id = builder.write_color(MOTION, MOTION_FORMAT);
        builder.set_execute_with_world(move |context, world, resources| {
            if let Err(error) = draw(context.pass(), world, resources, depth, motion_id) {
                tracing::warn!("world sprite motion unavailable: {error}");
            }
        });
    });
}

fn draw(
    pass: &mut RenderPass<'_>,
    world: &World,
    resources: &RenderResources<'_>,
    depth: TextureFormat,
    motion_id: acacia_render::VirtualResourceId,
) -> Result<(), ShaderError> {
    let (Some(history), Some(view), Some(sprites), Some(shaders), Some(sprite_view), Some(culler_res)) = (
        world.get_resource::<CurrentViewHistory>(),
        world.get_resource::<CurrentRenderView>(),
        world.get_resource::<SpriteRenderResources>(),
        world.get_resource::<ShaderVariantCache>(),
        world.get_resource::<SpriteViewBuffer>(),
        world.get_resource::<SpriteGpuCullerResource>(),
    ) else {
        return Ok(());
    };
    let Some(handle) = resources.allocations.attachment_handle(motion_id) else {
        return Ok(());
    };
    let Ok(texture) = resources.textures.texture(handle) else {
        return Ok(());
    };

    let prepared_view = culler_res.lock().prepared_view().clone();
    let use_bindless = prepared_view.gpu_indirect_ok && prepared_view.use_bindless;
    let target = Target {
        depth,
        samples: texture.sample_count(),
        bindless: use_bindless,
    };
    let expected_atlas_layout = if use_bindless {
        match sprites.bindless_atlas_bgl.as_ref() {
            Some(bgl) => bgl,
            None => return Ok(()),
        }
    } else {
        &sprites.atlas_bgl
    };

    let key = MotionTargetKey {
        device: resources.gpu.id(),
        target,
        view_layout: sprites.view_bgl.clone(),
        atlas_layout: expected_atlas_layout.clone(),
    };
    let state = history.state().get_or_default::<Mutex<SpriteMotionState>>();
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    let SpriteMotionState {
        frame,
        gpu,
        polygon_gpu,
    } = &mut *state;
    let Some(motion_gpu) = resolve_motion_gpu(gpu, frame, key, || {
        MotionGpu::new(resources.gpu, shaders.library(), &sprites, target)
    })?
    else {
        return Ok(());
    };

    let continuous = history.is_valid() && *frame == history.frame_index().checked_sub(1);
    *frame = Some(history.frame_index());
    let matrices = MotionView {
        current: view.unjittered_view_projection.to_cols_array_2d(),
        previous: if history.is_valid() {
            view.previous_view_projection
        } else {
            view.unjittered_view_projection
        }
        .to_cols_array_2d(),
        flags: [u32::from(continuous), 0, 0, 0],
    };
    let (pipeline, motion_view_bg) = match motion_gpu.upload_view(resources.gpu, &matrices) {
        Ok(pair) => pair,
        Err(error) => {
            *frame = None;
            return Err(error.into());
        }
    };
    let special_motion = if !prepared_view.polygon_draws.is_empty() || !prepared_view.material_draws.is_empty() {
        if !use_bindless {
            Some((pipeline.clone(), motion_view_bg.clone()))
        } else {
            let poly_target = Target {
                depth,
                samples: texture.sample_count(),
                bindless: false,
            };
            let poly_key = MotionTargetKey {
                device: resources.gpu.id(),
                target: poly_target,
                view_layout: sprites.view_bgl.clone(),
                atlas_layout: sprites.atlas_bgl.clone(),
            };
            let mut poly_frame = *frame;
            if let Some(poly_gpu) = resolve_motion_gpu(polygon_gpu, &mut poly_frame, poly_key, || {
                MotionGpu::new(resources.gpu, shaders.library(), &sprites, poly_target)
            })? {
                Some(poly_gpu.upload_view(resources.gpu, &matrices)?)
            } else {
                None
            }
        }
    } else {
        None
    };
    drop(state);

    pass.set_viewport(0.0, 0.0, texture.width() as f32, texture.height() as f32, 0.0, 1.0);
    pass.set_scissor_rect(0, 0, texture.width(), texture.height());

    if prepared_view.gpu_indirect_ok {
        let (Some(atlas_idx), Some(normal_idx)) = (
            world.get_resource::<SpriteAtlasIndex>(),
            world.get_resource::<SpriteNormalIndex>(),
        ) else {
            return Ok(());
        };
        if let Some(buffers) = culler_res.lock().draw_buffers(
            resources.gpu,
            &sprites,
            resources.textures,
            &atlas_idx,
            &normal_idx,
            use_bindless,
            false,
        )? {
            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, sprites.quad_vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, buffers.sorted_instances.slice(0..buffers.current_bytes));
            pass.set_vertex_buffer(
                2,
                buffers
                    .sorted_instances
                    .slice(buffers.current_bytes..buffers.current_bytes * 2),
            );
            pass.set_index_buffer(sprites.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
            pass.set_bind_group(0, &sprite_view.bind_group, &[]);
            if use_bindless {
                if let Some(atlas_bg) = buffers.bindless_atlas_bg.as_ref() {
                    pass.set_bind_group(1, atlas_bg, &[]);
                    pass.set_bind_group(2, &motion_view_bg, &[]);
                    pass.draw_indexed_indirect(&buffers.indirect_args, 0);
                }
            } else if let Some(entry) = atlas_idx.entries().first()
                && let Ok(atlas_view) = resources.textures.view(entry.texture)
                && let Ok(atlas_bg) = sprites.atlas_bind_group(
                    resources.gpu,
                    entry.texture,
                    prepared_view.uniform_filter_mode.unwrap_or(entry.filter_mode),
                    atlas_view,
                )
            {
                pass.set_bind_group(1, &atlas_bg, &[]);
                pass.set_bind_group(2, &motion_view_bg, &[]);
                pass.draw_indexed_indirect(&buffers.indirect_args, 0);
            }
        }
        if let Some((special_pipeline, special_view_bg)) = special_motion {
            if !prepared_view.polygon_draws.is_empty() {
                draw_polygon_motion(
                    pass,
                    world,
                    resources,
                    &sprites,
                    &sprite_view,
                    &culler_res,
                    &prepared_view.polygon_draws,
                    &special_pipeline,
                    &special_view_bg,
                )?;
            }
            if !prepared_view.material_draws.is_empty() {
                draw_material_motion(
                    pass,
                    world,
                    resources,
                    &sprites,
                    &sprite_view,
                    &culler_res,
                    &prepared_view.material_draws,
                    &special_pipeline,
                    &special_view_bg,
                )?;
            }
        }
        return Ok(());
    }

    // Capability fallback for non-bindless multi-atlas motion vectors.
    if let (Some(table), Some(atlas_idx)) = (
        world.get_resource::<SpriteGpuTable>(),
        world.get_resource::<SpriteAtlasIndex>(),
    ) {
        let entries = super::sprite_batch::cull_and_sort_table_records(table.records(), &prepared_view.params);
        if !entries.is_empty() {
            let current_vec: Vec<SpriteInstance> = entries.iter().map(|e| e.instance).collect();
            let prev_vec: Vec<SpriteInstance> = entries.iter().map(|e| e.previous).collect();
            let current_buf = resources
                .gpu
                .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                    label: Some("acacia.render2d.motion_fallback_current"),
                    contents: bytemuck::cast_slice(&current_vec),
                    usage: BufferUsages::VERTEX,
                })?;
            let prev_buf = resources
                .gpu
                .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                    label: Some("acacia.render2d.motion_fallback_prev"),
                    contents: bytemuck::cast_slice(&prev_vec),
                    usage: BufferUsages::VERTEX,
                })?;

            pass.set_pipeline(&pipeline);
            pass.set_vertex_buffer(0, sprites.quad_vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, current_buf.slice(..));
            pass.set_vertex_buffer(2, prev_buf.slice(..));
            pass.set_index_buffer(sprites.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
            pass.set_bind_group(0, &sprite_view.bind_group, &[]);
            pass.set_bind_group(2, &motion_view_bg, &[]);

            let mut i = 0usize;
            while i < entries.len() {
                let atlas_slot = entries[i].atlas_index;
                let filter_mode = entries[i].filter_mode;
                let mut j = i + 1;
                while j < entries.len() && entries[j].atlas_index == atlas_slot && entries[j].filter_mode == filter_mode
                {
                    j += 1;
                }
                if let Some(entry) = atlas_idx.entries().get(atlas_slot as usize)
                    && let Ok(atlas_view) = resources.textures.view(entry.texture)
                    && let Ok(atlas_bg) =
                        sprites.atlas_bind_group(resources.gpu, entry.texture, filter_mode, atlas_view)
                {
                    pass.set_bind_group(1, &atlas_bg, &[]);
                    pass.draw_indexed(0..6, 0, (i as u32)..(j as u32));
                }
                i = j;
            }
        }
    }
    if let Some((special_pipeline, special_view_bg)) = special_motion {
        if !prepared_view.polygon_draws.is_empty() {
            draw_polygon_motion(
                pass,
                world,
                resources,
                &sprites,
                &sprite_view,
                &culler_res,
                &prepared_view.polygon_draws,
                &special_pipeline,
                &special_view_bg,
            )?;
        }
        if !prepared_view.material_draws.is_empty() {
            draw_material_motion(
                pass,
                world,
                resources,
                &sprites,
                &sprite_view,
                &culler_res,
                &prepared_view.material_draws,
                &special_pipeline,
                &special_view_bg,
            )?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_polygon_motion(
    pass: &mut RenderPass<'_>,
    world: &World,
    resources: &RenderResources<'_>,
    sprites: &SpriteRenderResources,
    sprite_view: &SpriteViewBuffer,
    culler_res: &SpriteGpuCullerResource,
    draws: &[crate::gpu_table::PreparedPolygonDraw],
    pipeline: &RenderPipeline,
    motion_view_bg: &BindGroup,
) -> Result<(), GpuError> {
    let (Some(atlas_idx), Some(mesh_cache)) = (
        world.get_resource::<SpriteAtlasIndex>(),
        world.get_resource::<SpritePolygonMeshCache>(),
    ) else {
        return Ok(());
    };
    let Some((poly_buf, half_bytes)) = culler_res
        .lock()
        .ensure_polygon_instances_buffer(resources.gpu, draws)?
    else {
        return Ok(());
    };
    pass.set_pipeline(pipeline);
    pass.set_vertex_buffer(1, poly_buf.slice(0..half_bytes));
    pass.set_vertex_buffer(2, poly_buf.slice(half_bytes..half_bytes * 2));
    pass.set_bind_group(0, &sprite_view.bind_group, &[]);
    pass.set_bind_group(2, motion_view_bg, &[]);
    for (idx, draw) in draws.iter().enumerate() {
        let Some(mesh) = mesh_cache.get(draw.sprite_id) else {
            continue;
        };
        let Some(entry) = atlas_idx.entries().get(draw.atlas_index as usize) else {
            continue;
        };
        let Ok(atlas_view) = resources.textures.view(entry.texture) else {
            continue;
        };
        let Ok(atlas_bg) = sprites.atlas_bind_group(resources.gpu, entry.texture, draw.filter_mode, atlas_view) else {
            continue;
        };
        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
        pass.set_index_buffer(mesh.index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.draw_indexed(0..mesh.index_count, 0, (idx as u32)..(idx as u32 + 1));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_material_motion(
    pass: &mut RenderPass<'_>,
    world: &World,
    resources: &RenderResources<'_>,
    sprites: &SpriteRenderResources,
    sprite_view: &SpriteViewBuffer,
    culler_res: &SpriteGpuCullerResource,
    draws: &[crate::gpu_table::PreparedMaterialSpriteDraw],
    pipeline: &RenderPipeline,
    motion_view_bg: &BindGroup,
) -> Result<(), GpuError> {
    let Some(atlas_idx) = world.get_resource::<SpriteAtlasIndex>() else {
        return Ok(());
    };
    let mesh_cache = world.get_resource::<SpritePolygonMeshCache>();
    let Some((mat_buf, half_bytes)) =
        culler_res
            .lock()
            .ensure_material_instances_buffer(resources.gpu, draws, false)?
    else {
        return Ok(());
    };
    pass.set_pipeline(pipeline);
    pass.set_vertex_buffer(1, mat_buf.slice(0..half_bytes));
    pass.set_vertex_buffer(2, mat_buf.slice(half_bytes..half_bytes * 2));
    pass.set_bind_group(0, &sprite_view.bind_group, &[]);
    pass.set_bind_group(2, motion_view_bg, &[]);
    for (idx, draw) in draws.iter().enumerate() {
        let Some(entry) = atlas_idx.entries().get(draw.atlas_index as usize) else {
            continue;
        };
        let Ok(atlas_view) = resources.textures.view(entry.texture) else {
            continue;
        };
        let Ok(atlas_bg) = sprites.atlas_bind_group(resources.gpu, entry.texture, draw.filter_mode, atlas_view) else {
            continue;
        };
        let index_count = if let Some(sprite_id) = draw.mesh_sprite_id {
            let Some(mesh) = mesh_cache.as_deref().and_then(|cache| cache.get(sprite_id)) else {
                continue;
            };
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
            mesh.index_count
        } else {
            pass.set_vertex_buffer(0, sprites.quad_vertex_buffer.slice(..));
            pass.set_index_buffer(sprites.quad_index_buffer.slice(..), acacia_rhi::IndexFormat::Uint16);
            6
        };
        pass.set_bind_group(1, &atlas_bg, &[]);
        pass.draw_indexed(0..index_count, 0, (idx as u32)..(idx as u32 + 1));
    }
    Ok(())
}

struct MotionGpu {
    motion_layout: BindGroupLayout,
    pipeline: RenderPipeline,
    matrices: StreamedBuffer,
}

impl MotionGpu {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        sprites: &SpriteRenderResources,
        target: Target,
    ) -> Result<Self, ShaderError> {
        let motion_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("world sprite motion view"),
        )?;
        let (shader, atlas_layout) = if target.bindless {
            let shader = compile_sprite_bindless_shader(gpu, shaders, MOTION_FORMAT, SpriteTargetSpace::SceneReferred)?;
            let bgl = sprites
                .bindless_atlas_bgl
                .as_ref()
                .expect("bindless atlas layout present for bindless motion pipeline");
            (shader, bgl)
        } else {
            let shader = compile_sprite_shader(
                gpu,
                shaders,
                MOTION_FORMAT,
                SpriteAlphaEncoding::Straight,
                SpriteTargetSpace::SceneReferred,
            )?;
            (shader, &sprites.atlas_bgl)
        };
        let pipeline = create_sprite_pipeline(
            gpu,
            &shader,
            &sprites.view_bgl,
            atlas_layout,
            None,
            None,
            SpritePipelineDescriptor {
                motion_layout: Some(&motion_layout),
                color_format: MOTION_FORMAT,
                sample_count: target.samples,
                depth_format: Some(target.depth),
                alpha_mode: SpriteAlphaEncoding::Straight,
                lit: false,
            },
        )?;
        Ok(Self {
            motion_layout,
            pipeline,
            matrices: StreamedBuffer::new("world sprite motion view", BufferUsages::UNIFORM),
        })
    }

    fn upload_view(&self, gpu: &GpuDevice, matrices: &MotionView) -> Result<(RenderPipeline, BindGroup), GpuError> {
        let view = self
            .matrices
            .upload_bound(gpu, bytemuck::bytes_of(matrices), |buffer| {
                gpu.create_bind_group(&BindGroupDescriptor {
                    label: Some("world sprite motion view"),
                    layout: &self.motion_layout,
                    lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })
            })?;
        Ok((self.pipeline.clone(), view))
    }
}
