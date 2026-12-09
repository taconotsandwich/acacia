//! The motion of the objects that moved, written into
//! [`MOTION`](acacia_render::motion::MOTION) for the features that sample it.

use std::collections::{BTreeSet, HashMap};

mod instances;
mod warmup;

use acacia_ecs::{Resource, World};
use acacia_gpu::api;
use acacia_gpu::{BindGroupStore, GpuDevice, GpuError};
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderTargetSettings;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render3d::InstanceTable;
use acacia_rhi::Color;
use acacia_rhi::TextureFormat;
use acacia_shader::{ShaderError, ShaderVariantCache};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawCommand, DrawLists};
use crate::retarget::PipelineTarget;
use crate::unlit::UnlitPipelineRes;

/// The id of [`ObjectMotionFeature`].
pub const OBJECT_MOTION: &str = "acacia::object_motion";

/// Draws the opaque objects whose model matrix changed since the previous
/// frame a second time, over the depth their passes wrote, and writes how far
/// each of their pixels moved into `motion`. It draws only in the outputs a
/// feature samples `motion` in; see
/// [`CurrentRenderCameraOutput::motion_vectors`].
///
/// A pixel is written only where the object is the surface the depth holds,
/// so alpha-cut and dithered pixels keep the motion of what is behind them.
/// GPU-driven draws reuse their culled indices. Transmissive and transparent
/// draws write nothing.
pub struct ObjectMotionFeature;

impl RenderFeature for ObjectMotionFeature {
    fn id(&self) -> &'static str {
        OBJECT_MOTION
    }

    fn name(&self) -> &str {
        "Object Motion"
    }

    fn description(&self) -> &str {
        "Writes the screen motion of the objects that moved"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(MOTION.into())]
    }

    fn draws_in_output(&self, world: &World) -> bool {
        writes_motion(world)
    }

    fn warm(&self, world: &World, _path: acacia_render::feature::RenderingPath) -> Result<(), String> {
        warmup::warm(world)
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !writes_motion(world) || !graph.has_resource("depth") {
            return;
        }
        let target = PipelineTarget::of(
            &world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default(),
        );
        let key = PipelineKey::of(target);

        graph.add_pass("object_motion", |b| {
            acacia_render3d::depend_on_skinned_deformation(b);
            let instanced = instances::reads(b, world);
            b.write_color_with_clear(MOTION, MOTION_FORMAT, Color::TRANSPARENT);
            // Joins the depth's writers, loading and storing it while writing
            // nothing, so that it follows every pass that draws into the depth,
            // the passes that only read it included.
            b.write_depth("depth", target.depth_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(motion) = world.get_resource::<ObjectMotionGpu>() else {
                    tracing::warn!("object_motion: ObjectMotionGpu missing");
                    return;
                };
                let Some(pipelines) = motion.pipelines.get(&key) else {
                    tracing::warn!("object_motion: pipelines missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("object_motion: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    return;
                };
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("object_motion: camera bind group lookup failed");
                    return;
                };
                let Some(table_bg) = world
                    .get_resource::<InstanceTable>()
                    .and_then(|table| table.bind_group())
                    .and_then(|handle| res.bind_groups.get_group(handle).ok())
                else {
                    tracing::warn!("object_motion: instance table bind group missing");
                    return;
                };

                if instanced && let Ok(pipeline) = pipelines[2].resolve(res.gpu) {
                    instances::draw(ctx, world, res, &motion, &pipeline, camera_bg);
                }
                let pass = ctx.pass();
                pass.set_bind_group(0, camera_bg, &[]);
                let mut double_sided = None;
                let unlit_batch_only = instanced
                    && world
                        .get_resource::<crate::draw::GpuDrivenDraw>()
                        .is_some_and(|draw| draw.enabled)
                    && world
                        .get_resource::<crate::gpu_driven_unlit::UnlitGpuDrivenState>()
                        .is_none();
                for cmd in moving_draws(&draw_lists) {
                    // Standalone GPU-driven draws use the command only as a
                    // mesh/material template; its model is not another draw.
                    if unlit_batch_only && cmd.pipeline_kind == acacia_core::MaterialPipelineKind::Unlit {
                        continue;
                    }
                    let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
                        continue;
                    };
                    let Ok(previous_vb) = res
                        .buffers
                        .get(cmd.previous_vertex_buffer.unwrap_or(cmd.vertex_buffer()))
                    else {
                        continue;
                    };
                    let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                        continue;
                    };
                    if double_sided != Some(cmd.double_sided) {
                        let pipeline = match pipelines[usize::from(cmd.double_sided)].resolve(res.gpu) {
                            Ok(pipeline) => pipeline,
                            Err(error) => {
                                tracing::warn!(%error, "object motion pipeline unavailable");
                                continue;
                            }
                        };
                        pass.set_pipeline(&pipeline);
                        pass.set_bind_group(1, table_bg, &[]);
                        double_sided = Some(cmd.double_sided);
                    }
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_vertex_buffer(1, previous_vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);
                    pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
                }
            });
        });
    }
}

fn writes_motion(world: &World) -> bool {
    world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|output| output.motion_vectors)
}

/// The opaque draws of one object each whose model matrix changed.
fn moving_draws(draw_lists: &DrawLists) -> impl Iterator<Item = &DrawCommand> {
    [
        &draw_lists.gbuffer,
        &draw_lists.forward_pbr,
        &draw_lists.unlit,
        &draw_lists.lit,
        &draw_lists.stylized,
    ]
    .into_iter()
    .flatten()
    .filter(|cmd| cmd.moving && cmd.instances.is_none())
}

/// What an object motion pipeline is built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PipelineKey {
    depth_format: TextureFormat,
    sample_count: u32,
}

impl PipelineKey {
    fn of(target: PipelineTarget) -> Self {
        Self {
            depth_format: target.depth_format,
            sample_count: target.sample_count,
        }
    }
}

/// The object motion shader and its pipelines, for each target the outputs
/// that write motion draw into: culling back faces, then culling none.
pub struct ObjectMotionGpu {
    modules: [api::ShaderModule; 2],
    layouts: [api::PipelineLayout; 2],
    instance_layout: api::BindGroupLayout,
    pipelines: HashMap<PipelineKey, [acacia_gpu::pipeline_cache::RenderPipelineRequest; 3]>,
}

impl Resource for ObjectMotionGpu {}

#[derive(Debug)]
enum ObjectMotionError {
    Shader(ShaderError),
    Gpu(GpuError),
}

impl std::fmt::Display for ObjectMotionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shader(error) => write!(f, "{error}"),
            Self::Gpu(error) => write!(f, "{error}"),
        }
    }
}

impl From<ShaderError> for ObjectMotionError {
    fn from(error: ShaderError) -> Self {
        Self::Shader(error)
    }
}

impl From<GpuError> for ObjectMotionError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl ObjectMotionGpu {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderVariantCache,
        bind_groups: &BindGroupStore,
        unlit: &UnlitPipelineRes,
    ) -> Result<Self, ObjectMotionError> {
        let package = crate::shader_package::fixed(shaders.library(), "object_motion")?;
        let module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("object_motion"),
            package: &package,
        })?;
        let camera = bind_groups.get_layout(unlit.camera_bg_layout)?;
        let model = bind_groups.get_layout(unlit.model_bg_layout)?;
        let layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("object_motion"),
            bind_group_layouts: &[Some(camera), Some(model)],
            immediate_size: 0,
        })?;
        let package = crate::shader_package::variant(
            shaders.library(),
            "object_motion",
            BTreeSet::from(["GPU_DRIVEN_INSTANCING".to_string()]),
        )?;
        let instanced_module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("object_motion_instances"),
            package: &package,
        })?;
        let instance_layout = unlit.gpu_driven_instance_bgl.clone();
        let instanced_layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("object_motion_instances"),
            bind_group_layouts: &[Some(camera), Some(&instance_layout)],
            immediate_size: 0,
        })?;
        Ok(Self {
            modules: [module, instanced_module],
            layouts: [layout, instanced_layout],
            instance_layout,
            pipelines: HashMap::new(),
        })
    }

    fn create_pipelines(
        &self,
        key: PipelineKey,
    ) -> Result<[acacia_gpu::pipeline_cache::RenderPipelineRequest; 3], GpuError> {
        let vertex_layout = SurfaceVertex::position_only_layout();
        let previous_layout = acacia_rhi::VertexBufferLayout::new(
            vertex_layout.array_stride,
            acacia_rhi::VertexStepMode::Vertex,
            vec![acacia_rhi::VertexAttribute {
                format: acacia_rhi::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 1,
            }],
        );
        let vertex_layouts = [vertex_layout, previous_layout];
        let pipeline = |label, cull_mode, variant: usize| {
            acacia_gpu::pipeline_cache::RenderPipelineRequest::new(&api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&self.layouts[variant]),
                vertex: api::VertexState {
                    module: &self.modules[variant],
                    entry_point: Some("vs_main"),
                    buffers: &vertex_layouts[..if variant == 0 { 2 } else { 1 }],
                    compilation_options: Default::default(),
                },
                fragment: Some(api::FragmentState {
                    module: &self.modules[variant],
                    entry_point: Some("fs_main"),
                    targets: &[Some(acacia_rhi::ColorTargetState {
                        format: MOTION_FORMAT,
                        blend: None,
                        write_mask: acacia_rhi::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: acacia_rhi::PrimitiveState {
                    topology: acacia_rhi::PrimitiveTopology::TriangleList,
                    front_face: acacia_core::FrontFace::Ccw,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(acacia_rhi::DepthStencilState {
                    format: key.depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(acacia_core::CompareFunction::Equal),
                    stencil: acacia_rhi::StencilState::default(),
                    bias: acacia_rhi::DepthBiasState::default(),
                }),
                multisample: acacia_rhi::MultisampleState {
                    count: key.sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        Ok([
            pipeline("object_motion", Some(acacia_rhi::Face::Back), 0)?,
            pipeline("object_motion_double_sided", None, 0)?,
            pipeline("object_motion_instances", Some(acacia_rhi::Face::Back), 1)?,
        ])
    }
}

/// Make the object motion pipelines for the targets the current output
/// draws into, once it writes motion.
pub fn prepare_object_motion(world: &mut World) {
    if !writes_motion(world) {
        return;
    }
    let key = PipelineKey::of(PipelineTarget::of(
        &world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default(),
    ));
    let mut motion = world.remove_resource::<ObjectMotionGpu>();
    if motion
        .as_ref()
        .is_none_or(|motion| !motion.pipelines.contains_key(&key))
        && let Err(error) = add_pipelines(world, &mut motion, key)
    {
        tracing::error!("object motion unavailable: {error}");
    }
    if let Some(motion) = motion {
        world.insert_resource(motion);
    }
}

fn add_pipelines(
    world: &World,
    motion: &mut Option<ObjectMotionGpu>,
    key: PipelineKey,
) -> Result<(), ObjectMotionError> {
    let (Some(gpu), Some(shaders), Some(bind_groups), Some(unlit)) = (
        world.get_resource::<GpuDevice>(),
        world.get_resource::<ShaderVariantCache>(),
        world.get_resource::<BindGroupStore>(),
        world.get_resource::<UnlitPipelineRes>(),
    ) else {
        return Ok(());
    };
    if motion.is_none() {
        *motion = Some(ObjectMotionGpu::new(&gpu, &shaders, &bind_groups, &unlit)?);
    }
    let Some(motion) = motion.as_mut() else {
        return Ok(());
    };
    let pipelines = motion.create_pipelines(key)?;
    motion.pipelines.insert(key, pipelines);
    Ok(())
}

#[cfg(test)]
#[path = "tests/object_motion/mod.rs"]
mod tests;
