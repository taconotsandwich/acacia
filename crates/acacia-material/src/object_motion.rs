//! The motion of the objects that moved, written into
//! [`MOTION`](acacia_render::motion::MOTION) for the features that sample it.

use std::collections::{BTreeSet, HashMap};

mod warmup;

use acacia_ecs::{Resource, World};
use acacia_gpu::api;
use acacia_gpu::{BindGroupStore, GpuDevice, GpuError};
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderPassEvent;
use acacia_render::RenderTargetSettings;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render3d::InstanceTable;
use acacia_rhi::Color;
use acacia_rhi::TextureFormat;
use acacia_shader::{ShaderError, ShaderVariantCache};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawCommand, DrawLists};
use crate::retarget::PipelineTarget;
use crate::unlit::UnlitPipelineRes;

/// The id of [`AcaciaObjectMotionFeature`].
pub const OBJECT_MOTION: &str = "acacia::object_motion";

const MOTION_BUCKETS: &[crate::OpaqueBucket] = &[
    crate::OpaqueBucket::GBuffer,
    crate::OpaqueBucket::ForwardPbr,
    crate::OpaqueBucket::Unlit,
    crate::OpaqueBucket::Lit,
    crate::OpaqueBucket::Stylized,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MotionDrawMode {
    Deformed = 0,
    Rigid = 1,
}

/// Draws the opaque objects whose model matrix or deformation changed since the
/// previous frame, over the depth their passes wrote, and writes how far each
/// of their pixels moved into `motion`. It draws only in the outputs a feature
/// samples `motion` in; see [`CurrentRenderCameraOutput::motion_vectors`].
///
/// A pixel is written only where the object is the surface the depth holds,
/// so alpha-cut and dithered pixels keep the motion of what is behind them.
/// Rigid opaque draws reuse the GPU-culled [`crate::OpaqueBatches`] buffers;
/// deformed draws bind their previous vertex stream. Transmissive and
/// transparent draws write nothing.
pub struct AcaciaObjectMotionFeature;

impl AcaciaRenderFeature for AcaciaObjectMotionFeature {
    fn id(&self) -> &'static str {
        OBJECT_MOTION
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Object Motion"
    }

    fn description(&self) -> &str {
        "Writes the screen motion of the objects that moved"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !writes_motion(world) || !graph.has_resource("depth") {
                return;
            }
            crate::opaque_batches::compact::ensure_gpu_cull_pass(graph, world);
            let target = PipelineTarget::of(
                &world
                    .get_resource::<RenderTargetSettings>()
                    .map(|settings| *settings)
                    .unwrap_or_default(),
            );
            let key = PipelineKey::of(target);

            graph.add_pass("object_motion", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                let batch_buffers = crate::opaque_batches::draw::declare_opaque_batch_reads(b);
                let phase2_buffers = crate::opaque_batches::draw::declare_opaque_phase2_reads(b);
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

                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);

                    let used_gpu_batches = crate::opaque_batches::draw::try_draw_rigid_motion_batches(
                        pass,
                        world,
                        res,
                        batch_buffers,
                        MOTION_BUCKETS,
                        |double_sided| pipelines.request(MotionDrawMode::Rigid, double_sided).resolve(res.gpu),
                    )
                    .is_some();
                    let _ = crate::opaque_batches::draw::try_draw_rigid_motion_batches(
                        pass,
                        world,
                        res,
                        phase2_buffers,
                        &[crate::OpaqueBucket::GBuffer],
                        |double_sided| pipelines.request(MotionDrawMode::Rigid, double_sided).resolve(res.gpu),
                    );

                    let table_bg = world
                        .get_resource::<InstanceTable>()
                        .and_then(|table| table.bind_group())
                        .and_then(|handle| res.bind_groups.get_group(handle).ok());
                    let Some(table_bg) = table_bg else {
                        if !used_gpu_batches {
                            tracing::warn!("object_motion: instance table bind group missing");
                        }
                        return;
                    };

                    let mut active_pipeline: Option<(MotionDrawMode, bool)> = None;
                    for cmd in moving_draws(&draw_lists) {
                        if used_gpu_batches && cmd.previous_vertex_buffer.is_none() {
                            continue;
                        }
                        let mode = draw_mode_for_command(cmd);
                        let Ok(vb) = res.buffers.get(cmd.vertex_buffer()) else {
                            continue;
                        };
                        let previous_vb = match mode {
                            MotionDrawMode::Deformed => {
                                let Ok(prev) = res
                                    .buffers
                                    .get(cmd.previous_vertex_buffer.unwrap_or(cmd.vertex_buffer()))
                                else {
                                    continue;
                                };
                                Some(prev)
                            }
                            MotionDrawMode::Rigid => None,
                        };
                        let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                            continue;
                        };
                        let state = (mode, cmd.double_sided);
                        if active_pipeline != Some(state) {
                            let pipeline = match pipelines.request(mode, cmd.double_sided).resolve(res.gpu) {
                                Ok(pipeline) => pipeline,
                                Err(acacia_gpu::GpuError::PipelineNotReady) => continue,
                                Err(error) => {
                                    tracing::warn!(%error, "object motion pipeline unavailable");
                                    continue;
                                }
                            };
                            pass.set_pipeline(&pipeline);
                            pass.set_bind_group(1, table_bg, &[]);
                            active_pipeline = Some(state);
                        }
                        pass.set_vertex_buffer(0, vb.slice(..));
                        if let Some(prev) = previous_vb {
                            pass.set_vertex_buffer(1, prev.slice(..));
                        }
                        pass.set_index_buffer(ib.slice(..), acacia_rhi::IndexFormat::Uint32);
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, cmd.instance_range());
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaObjectMotionFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(MOTION.into())]
    }

    fn warm(
        &self,
        world: &World,
        _path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        warmup::warm(world)
    }

    fn draws_in_output(&self, world: &World) -> bool {
        writes_motion(world)
    }
}

fn draw_mode_for_command(cmd: &DrawCommand) -> MotionDrawMode {
    if cmd.previous_vertex_buffer.is_some() {
        MotionDrawMode::Deformed
    } else {
        MotionDrawMode::Rigid
    }
}

fn writes_motion(world: &World) -> bool {
    world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|output| output.motion_vectors)
}

/// The opaque draws of one object each whose model matrix or deformation changed.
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

struct ObjectMotionPipelines {
    deformed: [acacia_gpu::pipeline_cache::RenderPipelineRequest; 2],
    rigid: [acacia_gpu::pipeline_cache::RenderPipelineRequest; 2],
}

impl ObjectMotionPipelines {
    fn request(&self, mode: MotionDrawMode, double_sided: bool) -> &acacia_gpu::pipeline_cache::RenderPipelineRequest {
        let side = usize::from(double_sided);
        match mode {
            MotionDrawMode::Deformed => &self.deformed[side],
            MotionDrawMode::Rigid => &self.rigid[side],
        }
    }
}

/// The object motion shader and its pipelines, for each target the outputs
/// that write motion draw into: deformed (2 VBs) and rigid (1 VB), each
/// culling back faces or culling none.
pub struct ObjectMotionGpu {
    modules: [api::ShaderModule; 2],
    layout: api::PipelineLayout,
    pipelines: HashMap<PipelineKey, ObjectMotionPipelines>,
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

impl From<ObjectMotionError> for acacia_render::PipelineWarmupError {
    fn from(error: ObjectMotionError) -> Self {
        match error {
            ObjectMotionError::Shader(error) => Self::Shader(error),
            ObjectMotionError::Gpu(error) => Self::Gpu(error),
        }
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
        let deformed_module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("object_motion"),
            package: &package,
        })?;
        let rigid_package = crate::shader_package::variant(
            shaders.library(),
            "object_motion",
            BTreeSet::from(["RIGID_INSTANCING".to_string()]),
        )?;
        let rigid_module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("object_motion_rigid"),
            package: &rigid_package,
        })?;
        let camera = bind_groups.get_layout(unlit.camera_bg_layout)?;
        let model = bind_groups.get_layout(unlit.model_bg_layout)?;
        let layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("object_motion"),
            bind_group_layouts: &[Some(camera), Some(model)],
            immediate_size: 0,
        })?;
        Ok(Self {
            modules: [deformed_module, rigid_module],
            layout,
            pipelines: HashMap::new(),
        })
    }

    fn create_pipelines(&self, key: PipelineKey) -> Result<ObjectMotionPipelines, GpuError> {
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
        let pipeline = |label, cull_mode, mode: MotionDrawMode| {
            let variant = mode as usize;
            let buffer_count = match mode {
                MotionDrawMode::Deformed => 2,
                MotionDrawMode::Rigid => 1,
            };
            acacia_gpu::pipeline_cache::RenderPipelineRequest::new(&api::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&self.layout),
                vertex: api::VertexState {
                    module: &self.modules[variant],
                    entry_point: Some("vs_main"),
                    buffers: &vertex_layouts[..buffer_count],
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
        Ok(ObjectMotionPipelines {
            deformed: [
                pipeline("object_motion", Some(acacia_rhi::Face::Back), MotionDrawMode::Deformed)?,
                pipeline("object_motion_double_sided", None, MotionDrawMode::Deformed)?,
            ],
            rigid: [
                pipeline(
                    "object_motion_rigid",
                    Some(acacia_rhi::Face::Back),
                    MotionDrawMode::Rigid,
                )?,
                pipeline("object_motion_rigid_double_sided", None, MotionDrawMode::Rigid)?,
            ],
        })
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
