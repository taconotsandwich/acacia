use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferUsages, RenderPass,
    RenderPipeline, ShaderStages, TextureFormat, VertexAttribute, VertexBufferLayout, VertexFormat,
    VertexStepMode,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError, StreamedBuffer, TextureStore};
use acacia_render::camera::{CurrentRenderCameraOutput, CurrentRenderView};
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render::{CurrentViewHistory, RenderGraph, RenderResources};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use bytemuck::{Pod, Zeroable};

use crate::frame_prep::{SpriteInstanceBuffer, SpritePreparedFrame};
use crate::instance::SpriteInstance;
use crate::pipeline::{
    compile_sprite_shader, create_sprite_pipeline, SpritePipelineDescriptor, SpriteTargetSpace,
};
use crate::render_resources::SpriteRenderResources;
use crate::sprite_asset::AlphaMode;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MotionView {
    current: [[f32; 4]; 4],
    previous: [[f32; 4]; 4],
}

const _: () = assert!(std::mem::size_of::<MotionView>() == 128);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    depth: TextureFormat,
    samples: u32,
}

#[derive(Default)]
struct SpriteMotionState {
    frame: Option<u64>,
    previous: HashMap<Entity, SpriteInstance>,
    vertices: Vec<SpriteInstance>,
    gpu: Option<MotionGpu>,
}

// SAFETY: Like SpriteViewBuffer, this WebGPU state stays on the browser render
// thread. The supported wasm runtime runs ECS/render work on that thread;
// this impl only meets ViewState's storage bound. Revisit before worker rendering.
#[cfg(target_arch = "wasm32")]
unsafe impl Send for SpriteMotionState {}

impl SpriteMotionState {
    fn prepare(
        &mut self,
        frame: &SpritePreparedFrame,
        history: &CurrentViewHistory,
        textures: &TextureStore,
    ) {
        let continuous = history.is_valid() && self.frame == history.frame_index().checked_sub(1);
        self.vertices.clear();
        self.vertices.extend(frame.sprites.iter().map(|sprite| {
            if continuous {
                self.previous
                    .get(&sprite.entity)
                    .copied()
                    .unwrap_or(sprite.instance)
            } else {
                sprite.instance
            }
        }));
        self.previous.clear();
        self.previous
            .extend(frame.sprites.iter().filter_map(|sprite| {
                sprite
                    .atlas_texture
                    .filter(|texture| textures.view(*texture).is_ok())
                    .map(|_| (sprite.entity, sprite.instance))
            }));
        self.frame = Some(history.frame_index());
    }
}

pub(crate) fn previous_vertex_layout() -> VertexBufferLayout<'static> {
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
    VertexBufferLayout {
        array_stride: std::mem::size_of::<SpriteInstance>() as u64,
        step_mode: VertexStepMode::Instance,
        attributes: ATTRIBUTES,
    }
}

pub(super) fn build(graph: &mut RenderGraph, world: &World, depth: Option<TextureFormat>) {
    let Some(depth) = depth else {
        return;
    };
    if !graph.has_resource(MOTION)
        || !world
            .get_resource::<CurrentRenderCameraOutput>()
            .is_some_and(|output| output.motion_vectors)
        || world
            .get_resource::<SpritePreparedFrame>()
            .is_none_or(|frame| frame.sprites.is_empty())
    {
        return;
    }
    graph.add_pass("world_sprite_motion", |builder| {
        builder.read_depth("depth");
        builder.write_color(MOTION, MOTION_FORMAT);
        builder.set_execute_with_world(move |context, world, resources| {
            if let Err(error) = draw(context.pass(), world, resources, depth) {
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
) -> Result<(), ShaderError> {
    let Some(history) = world.get_resource::<CurrentViewHistory>() else {
        return Ok(());
    };
    let Some(view) = world.get_resource::<CurrentRenderView>() else {
        return Ok(());
    };
    let Some(prepared) = world.get_resource::<SpritePreparedFrame>() else {
        return Ok(());
    };
    let Some(sprites) = world.get_resource::<SpriteRenderResources>() else {
        return Ok(());
    };
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        return Ok(());
    };
    if !world
        .get_resource::<SpriteInstanceBuffer>()
        .is_some_and(|buffer| buffer.buffer().is_some())
    {
        return Ok(());
    }
    let Some(id) = resources.resource_names.get(MOTION) else {
        return Ok(());
    };
    let Some(handle) = resources.allocations.attachment_handle(*id) else {
        return Ok(());
    };
    let Ok(texture) = resources.textures.texture(handle) else {
        return Ok(());
    };
    let target = Target {
        depth,
        samples: texture.sample_count(),
    };
    let state = history.state().get_or_default::<Mutex<SpriteMotionState>>();
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    let rebuild = state.gpu.as_ref().is_none_or(|draw| {
        draw.target != target
            || draw.device != resources.gpu.id()
            || draw.view_layout != sprites.view_bgl
            || draw.atlas_layout != sprites.atlas_bgl
    });
    if rebuild {
        state.gpu = Some(MotionGpu::new(
            resources.gpu,
            shaders.library(),
            &sprites,
            target,
        )?);
        state.previous.clear();
        state.frame = None;
    }
    state.prepare(&prepared, &history, resources.textures);
    let matrices = MotionView {
        current: view.unjittered_view_projection.to_cols_array_2d(),
        previous: if history.is_valid() {
            view.previous_view_projection
        } else {
            view.unjittered_view_projection
        }
        .to_cols_array_2d(),
    };
    let upload = state
        .gpu
        .as_ref()
        .expect("sprite motion GPU prepared")
        .upload(resources.gpu, &state.vertices, &matrices);
    let draw = match upload {
        Ok(draw) => draw,
        Err(error) => {
            state.frame = None;
            return Err(error.into());
        }
    };
    let mut batches = Vec::new();
    super::collect_sprite_batches(&prepared.sprites, false, &mut batches);
    drop(prepared);
    drop(sprites);
    drop(state);
    pass.set_viewport(
        0.0,
        0.0,
        texture.width() as f32,
        texture.height() as f32,
        0.0,
        1.0,
    );
    pass.set_scissor_rect(0, 0, texture.width(), texture.height());
    for batch in batches {
        if let super::OrderedRenderDrawKind2D::SpriteBatch { start, end } = batch.kind {
            super::submit_sprite_batch(
                world,
                pass,
                resources.gpu,
                resources.textures,
                start..end,
                super::SpriteBatchPipeline::Motion(&draw),
            );
        }
    }
    Ok(())
}

pub(super) struct MotionDraw {
    pub(super) pipeline: RenderPipeline,
    pub(super) previous: Buffer,
    pub(super) view: BindGroup,
}

struct MotionGpu {
    device: GpuDeviceId,
    target: Target,
    view_layout: BindGroupLayout,
    atlas_layout: BindGroupLayout,
    motion_layout: BindGroupLayout,
    pipeline: RenderPipeline,
    previous: StreamedBuffer,
    matrices: StreamedBuffer,
}

impl MotionGpu {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        sprites: &SpriteRenderResources,
        target: Target,
    ) -> Result<Self, ShaderError> {
        let motion_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("world sprite motion view"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })?;
        let shader = compile_sprite_shader(
            gpu,
            shaders,
            MOTION_FORMAT,
            AlphaMode::Straight,
            SpriteTargetSpace::SceneReferred,
        )?;
        let pipeline = create_sprite_pipeline(
            gpu,
            &shader,
            &sprites.view_bgl,
            &sprites.atlas_bgl,
            None,
            None,
            SpritePipelineDescriptor {
                motion_layout: Some(&motion_layout),
                color_format: MOTION_FORMAT,
                sample_count: target.samples,
                depth_format: Some(target.depth),
                alpha_mode: AlphaMode::Straight,
                lit: false,
            },
        )?;
        Ok(Self {
            device: gpu.id(),
            target,
            view_layout: sprites.view_bgl.clone(),
            atlas_layout: sprites.atlas_bgl.clone(),
            motion_layout,
            pipeline,
            previous: StreamedBuffer::new("world sprite previous vertices", BufferUsages::VERTEX),
            matrices: StreamedBuffer::new("world sprite motion view", BufferUsages::UNIFORM),
        })
    }

    fn upload(
        &self,
        gpu: &GpuDevice,
        vertices: &[SpriteInstance],
        matrices: &MotionView,
    ) -> Result<MotionDraw, GpuError> {
        let view = self
            .matrices
            .upload_bound(gpu, bytemuck::bytes_of(matrices), |buffer| {
                gpu.create_bind_group(&BindGroupDescriptor {
                    label: Some("world sprite motion view"),
                    layout: &self.motion_layout,
                    entries: &[BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                })
            })?;
        Ok(MotionDraw {
            pipeline: self.pipeline.clone(),
            previous: self.previous.upload(gpu, bytemuck::cast_slice(vertices))?,
            view,
        })
    }
}
