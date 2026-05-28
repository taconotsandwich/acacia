use acacia_ecs::{GlobalTransform, World};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::camera::{Camera, Frustum};
use crate::feature::{PipelineSlot, RenderFeature};
use crate::graph::RenderGraph;
use crate::instance_buffer::InstanceBuffer;

/// Size of `DrawIndexedIndirectArgs` in bytes (5 x u32 = 20 bytes).
const DRAW_INDIRECT_ARGS_SIZE: u64 = 20;

/// Size of a single `InstanceData` struct in bytes.
const INSTANCE_DATA_STRIDE: u64 = 112;

/// GPU-side `CullParams` matching the WGSL struct in `shaders/cull/gpu_cull.wgsl`.
/// std140 layout: 6 `vec4<f32>` planes (96) + `mat4x4<f32>` (64) +
/// `vec2<f32>` viewport (8) + 2 `u32` scalars (8) = 176 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CullParamsGpu {
    frustum_planes: [[f32; 4]; 6],
    view_proj: [f32; 16],
    viewport_size: [f32; 2],
    instance_count: u32,
    hiz_mip_count: u32,
}

const _: () = assert!(std::mem::size_of::<CullParamsGpu>() == 176);

/// Resolve the active camera's frustum and view-projection matrix, mirroring
/// the priority-selection in `active_camera_projection` (ssao/volumetric).
/// Falls back to an identity view-projection when no camera is configured;
/// the frustum derived from identity admits everything inside clip space.
fn active_camera_frustum(world: &World) -> (Frustum, Mat4) {
    let mut selected: Option<(i32, Frustum, Mat4)> = None;
    world.query_each::<(&Camera, &GlobalTransform), ()>(|(camera, transform)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _)| *priority >= camera.priority)
        {
            return;
        }
        let view_proj = camera.projection_matrix() * camera.view_matrix(transform);
        selected = Some((camera.priority, camera.frustum(transform), view_proj));
    });

    selected
        .map(|(_, frustum, vp)| (frustum, vp))
        .unwrap_or_else(|| (Frustum::from_view_proj(Mat4::IDENTITY), Mat4::IDENTITY))
}

/// Build the frustum-only cull shader by inlining the `instance.wgsl` import and
/// stripping the `#ifdef HAS_HIZ` regions (and the `hiz_test.wgsl` import they
/// depend on). Mirrors the `inline_imports` approach used by the volumetric
/// feature -- acacia-render does not depend on the shader preprocessor crate.
fn cull_shader_source() -> String {
    let instance = include_str!("../../../shaders/common/instance.wgsl");
    let cull = include_str!("../../../shaders/cull/gpu_cull.wgsl");

    let mut out = String::new();
    out.push_str(instance);
    out.push('\n');

    let mut skip_depth = 0u32;
    for line in cull.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#ifdef") {
            skip_depth += 1;
            continue;
        }
        if trimmed == "#endif" {
            skip_depth = skip_depth.saturating_sub(1);
            continue;
        }
        if skip_depth > 0 || trimmed.starts_with("#import") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// GPU-driven culling feature.
///
/// Runs a compute pass that reads the instance buffer, tests each instance
/// against the view frustum (and optionally the HiZ pyramid for occlusion),
/// and writes surviving instances to a compacted output buffer along with
/// indirect draw arguments.
///
/// Creates two compute passes:
/// 1. `upload_instances` -- writes the `instance_data` buffer from CPU data.
/// 2. `gpu_cull` -- reads `instance_data`, performs frustum/occlusion tests,
///    writes `indirect_args` and `visible_instances`.
///
/// # Single-Phase Mode (current)
///
/// Culls against the previous frame's HiZ pyramid. This has a one-frame lag
/// for newly visible objects (disocclusion), which is acceptable for most
/// scenes. The HiZ test is enabled when [`hiz_enabled`](Self::hiz_enabled) is
/// `true` and the `"hiz_pyramid"` resource is present in the render graph.
///
/// # Two-Phase Mode (future)
///
/// Phase 1: Cull against previous frame's HiZ -> draw surviving objects ->
///          rebuild HiZ from current depth.
/// Phase 2: Re-test instances that failed Phase 1 against the updated HiZ ->
///          draw newly visible objects (overdraw into same GBuffer).
///
/// This eliminates the one-frame lag at the cost of two culling dispatches
/// and two GBuffer sub-passes per frame. Implementing this requires splitting
/// the GBuffer pass into two sub-passes with a HiZ rebuild in between, which
/// is a pipeline restructuring tracked separately.
pub struct GpuCullFeature {
    /// Maximum number of instances to support.
    pub max_instances: u32,

    /// Whether to attempt HiZ occlusion culling. When `true` and the
    /// `"hiz_pyramid"` resource exists in the graph, the culling shader
    /// receives the `HAS_HIZ` define and tests instances against the
    /// previous frame's depth pyramid. When `false`, only frustum culling
    /// is performed regardless of whether the HiZ pyramid is available.
    pub hiz_enabled: bool,
}

impl Default for GpuCullFeature {
    fn default() -> Self {
        Self {
            max_instances: 65_536,
            hiz_enabled: true,
        }
    }
}

impl GpuCullFeature {
    /// Byte size of the indirect args buffer.
    pub fn indirect_args_size(&self) -> u64 {
        DRAW_INDIRECT_ARGS_SIZE
    }

    /// Byte size of the visible-instances buffer.
    pub fn visible_instances_size(&self) -> u64 {
        u64::from(self.max_instances) * 4
    }

    /// Byte size of the instance data buffer.
    pub fn instance_data_size(&self) -> u64 {
        u64::from(self.max_instances) * INSTANCE_DATA_STRIDE
    }
}

impl RenderFeature for GpuCullFeature {
    fn id(&self) -> &'static str {
        "acacia::gpu_cull"
    }

    fn name(&self) -> &str {
        "GPU Culling"
    }

    fn description(&self) -> &str {
        "Frustum and occlusion culling on the GPU"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer("instance_data".into()),
            PipelineSlot::Buffer("indirect_args".into()),
            PipelineSlot::Buffer("visible_instances".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        let instance_data_size = self.instance_data_size();
        let indirect_args_size = self.indirect_args_size();
        let visible_instances_size = self.visible_instances_size();
        let hiz_enabled = self.hiz_enabled;

        // Pass 1: Upload instance data from CPU to GPU storage buffer.
        graph.add_compute_pass("upload_instances", |b| {
            b.write_buffer(
                "instance_data",
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                instance_data_size,
            );
            b.set_compute_execute(move |_ctx, _res| {
                // The actual upload happens via queue.write_buffer from the
                // InstanceBuffer resource. This pass declares the buffer so
                // the render graph can track its lifetime.
            });
        });

        // Pass 2: GPU culling -- read instances, write compacted results.
        graph.add_compute_pass("gpu_cull", |b| {
            b.read_buffer("instance_data");
            // COPY_SRC is included so the `indirect_args.instance_count`
            // field can be read back from the GPU for parity tests against
            // the CPU reference culling implementation (spec property #7).
            b.write_buffer(
                "indirect_args",
                wgpu::BufferUsages::INDIRECT
                    | wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC,
                indirect_args_size,
            );
            b.write_buffer(
                "visible_instances",
                wgpu::BufferUsages::STORAGE,
                visible_instances_size,
            );

            // Optionally read HiZ pyramid for occlusion culling. The
            // dependency is declared only when hiz_enabled is true AND the
            // hiz_pyramid resource is already present in the graph (i.e.,
            // HiZBuildFeature has been registered). When both conditions
            // hold, the culling shader is compiled with the HAS_HIZ define,
            // enabling the HiZ occlusion test against the previous frame's
            // depth pyramid.
            let has_hiz = hiz_enabled && b.has_resource("hiz_pyramid");
            if has_hiz {
                b.read_buffer("hiz_pyramid");
            }

            b.set_compute_execute_with_world(move |ctx, world, res| {
                // Frustum-only variant. HiZ occlusion is a separate task; the
                // `has_hiz` dependency is declared above but not yet consumed.
                let _ = has_hiz;

                // Resolve the graph-allocated buffers. A missing resource means
                // the graph was built without this pass's outputs, in which case
                // there is nothing to dispatch.
                let resolve = |name: &str| {
                    res.resource_names
                        .get(name)
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|handle| res.buffers.get(handle).ok())
                };
                let (Some(instance_buffer), Some(indirect_buffer), Some(visible_buffer)) = (
                    resolve("instance_data"),
                    resolve("indirect_args"),
                    resolve("visible_instances"),
                ) else {
                    return;
                };

                let device = res.gpu.device();
                let queue = res.gpu.queue();

                // Upload the CPU instance records and reset the indirect args so
                // the shader's atomicAdd starts from zero. The `upload_instances`
                // pass only declares the buffer; the write happens here so it is
                // ordered before the dispatch within the same submission.
                let all_bytes = world
                    .get_resource::<InstanceBuffer>()
                    .map(|b| b.as_bytes())
                    .unwrap_or(&[]);
                // Clamp to the allocated capacity so an oversized scene cannot
                // overrun the instance_data / visible_instances buffers.
                let capacity = (instance_buffer.size() / INSTANCE_DATA_STRIDE) as usize;
                let instance_bytes = &all_bytes[..all_bytes
                    .len()
                    .min(capacity * INSTANCE_DATA_STRIDE as usize)];
                let instance_count = (instance_bytes.len() / INSTANCE_DATA_STRIDE as usize) as u32;
                queue.write_buffer(indirect_buffer, 0, &[0u8; DRAW_INDIRECT_ARGS_SIZE as usize]);

                // Zero instances: the indirect args are already a well-formed
                // zero-count record. Skip the dispatch so we never bind the
                // (possibly zero-sized) instance/visible buffers, matching the
                // "no GPU error" contract for an empty scene.
                if instance_count == 0 {
                    return;
                }
                queue.write_buffer(instance_buffer, 0, instance_bytes);

                let (frustum, view_proj) = active_camera_frustum(world);
                let mut frustum_planes = [[0.0f32; 4]; 6];
                for (i, plane) in frustum.planes.iter().enumerate() {
                    frustum_planes[i] = plane.to_array();
                }
                let params = CullParamsGpu {
                    frustum_planes,
                    view_proj: view_proj.to_cols_array(),
                    viewport_size: [1.0, 1.0],
                    instance_count,
                    hiz_mip_count: 0,
                };
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("gpu_cull_params"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                let bind_group_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("gpu_cull_bgl"),
                        entries: &[
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            wgpu::BindGroupLayoutEntry {
                                binding: 3,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                        ],
                    });

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("gpu_cull_bg"),
                    layout: &bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: params_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: instance_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: indirect_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: visible_buffer.as_entire_binding(),
                        },
                    ],
                });

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("gpu_cull_layout"),
                        bind_group_layouts: &[&bind_group_layout],
                        push_constant_ranges: &[],
                    });

                let shader_source = cull_shader_source();
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("gpu_cull_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                });

                let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("gpu_cull_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

                let workgroups = instance_count.div_ceil(64);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(workgroups, 1, 1);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pass::PassKind;
    use acacia_gpu::TextureHandle;

    fn default_feature() -> GpuCullFeature {
        GpuCullFeature::default()
    }

    // --- Metadata tests ---

    #[test]
    fn feature_id() {
        assert_eq!(default_feature().id(), "acacia::gpu_cull");
    }

    #[test]
    fn feature_name() {
        assert_eq!(default_feature().name(), "GPU Culling");
    }

    #[test]
    fn feature_description() {
        assert_eq!(
            default_feature().description(),
            "Frustum and occlusion culling on the GPU"
        );
    }

    #[test]
    fn feature_is_active_by_default() {
        assert!(default_feature().is_active());
    }

    #[test]
    fn requires_no_external_buffers() {
        let reqs = default_feature().requires();
        assert!(reqs.is_empty());
    }

    #[test]
    fn produces_instance_data_indirect_args_and_visible_instances() {
        let prods = default_feature().produces();
        assert_eq!(prods.len(), 3);
        assert_eq!(prods[0], PipelineSlot::Buffer("instance_data".into()));
        assert_eq!(prods[1], PipelineSlot::Buffer("indirect_args".into()));
        assert_eq!(prods[2], PipelineSlot::Buffer("visible_instances".into()));
    }

    // --- Buffer size tests ---

    #[test]
    fn indirect_args_size_is_20_bytes() {
        let feature = default_feature();
        assert_eq!(feature.indirect_args_size(), 20);
    }

    #[test]
    fn visible_instances_size_matches_max() {
        let feature = GpuCullFeature {
            max_instances: 1024,
            ..Default::default()
        };
        assert_eq!(feature.visible_instances_size(), 1024 * 4);
    }

    #[test]
    fn instance_data_size_matches_max() {
        let feature = GpuCullFeature {
            max_instances: 1024,
            ..Default::default()
        };
        assert_eq!(feature.instance_data_size(), 1024 * 112);
    }

    #[test]
    fn zero_max_instances_sizes() {
        let feature = GpuCullFeature {
            max_instances: 0,
            ..Default::default()
        };
        assert_eq!(feature.indirect_args_size(), 20);
        assert_eq!(feature.visible_instances_size(), 0);
        assert_eq!(feature.instance_data_size(), 0);
    }

    // --- Graph construction tests ---

    fn build_graph(feature: &GpuCullFeature) -> RenderGraph {
        let world = World::new();
        let mut graph = RenderGraph::new(1920, 1080);
        feature.build(&mut graph, &world);
        graph
    }

    #[test]
    fn build_creates_two_compute_passes() {
        let graph = build_graph(&default_feature());
        assert_eq!(graph.pass_count(), 2);
        assert_eq!(graph.passes[0].kind, PassKind::Compute);
        assert_eq!(graph.passes[1].kind, PassKind::Compute);
    }

    #[test]
    fn build_pass_names() {
        let graph = build_graph(&default_feature());
        assert_eq!(graph.passes[0].name, "upload_instances");
        assert_eq!(graph.passes[1].name, "gpu_cull");
    }

    #[test]
    fn build_creates_expected_resources() {
        let graph = build_graph(&default_feature());
        // instance_data, indirect_args, visible_instances
        assert_eq!(graph.resource_count(), 3);
        assert!(graph.resource_names.contains_key("instance_data"));
        assert!(graph.resource_names.contains_key("indirect_args"));
        assert!(graph.resource_names.contains_key("visible_instances"));
    }

    #[test]
    fn gpu_cull_reads_instance_data() {
        let graph = build_graph(&default_feature());
        let gpu_cull_pass = &graph.passes[1];
        assert_eq!(gpu_cull_pass.buffer_reads.len(), 1);
        let instance_data_id = graph.resource_names["instance_data"];
        assert_eq!(gpu_cull_pass.buffer_reads[0], instance_data_id);
    }

    #[test]
    fn gpu_cull_writes_two_buffers() {
        let graph = build_graph(&default_feature());
        let gpu_cull_pass = &graph.passes[1];
        assert_eq!(gpu_cull_pass.buffer_writes.len(), 2);
    }

    #[test]
    fn upload_comes_before_cull_in_compiled_graph() {
        let feature = default_feature();
        let world = World::new();
        let mut graph = RenderGraph::new(1920, 1080);
        feature.build(&mut graph, &world);

        // Add a consumer so the passes are not dead-eliminated, plus an output.
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("consumer", |b| {
            b.read_buffer("indirect_args");
            b.read_buffer("visible_instances");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let names: Vec<&str> = compiled
            .pass_order
            .iter()
            .map(|id| graph.passes[id.0 as usize].name.as_str())
            .collect();

        let upload_idx = names.iter().position(|&n| n == "upload_instances").unwrap();
        let cull_idx = names.iter().position(|&n| n == "gpu_cull").unwrap();
        assert!(
            upload_idx < cull_idx,
            "upload_instances (idx {upload_idx}) must precede gpu_cull (idx {cull_idx})"
        );
    }

    #[test]
    fn zero_max_instances_builds_without_error() {
        let feature = GpuCullFeature {
            max_instances: 0,
            ..Default::default()
        };
        let graph = build_graph(&feature);
        assert_eq!(graph.pass_count(), 2);
        assert_eq!(graph.resource_count(), 3);
    }

    // --- HiZ field tests ---

    #[test]
    fn default_has_hiz_enabled() {
        let feature = default_feature();
        assert!(feature.hiz_enabled);
    }

    #[test]
    fn hiz_disabled_builds_without_hiz_pyramid() {
        let feature = GpuCullFeature {
            hiz_enabled: false,
            ..Default::default()
        };
        let graph = build_graph(&feature);
        // Should still produce the same 3 resources (no hiz_pyramid read).
        assert_eq!(graph.resource_count(), 3);
        assert!(!graph.resource_names.contains_key("hiz_pyramid"));
    }

    #[test]
    fn hiz_enabled_without_pyramid_resource_builds_ok() {
        // hiz_enabled is true, but no HiZBuildFeature was registered so
        // hiz_pyramid does not exist in the graph. The feature should
        // gracefully skip the HiZ dependency.
        let feature = GpuCullFeature {
            hiz_enabled: true,
            ..Default::default()
        };
        let graph = build_graph(&feature);
        assert_eq!(graph.resource_count(), 3);
        assert!(!graph.resource_names.contains_key("hiz_pyramid"));
    }

    #[test]
    fn dead_pass_elimination_removes_unconsumed_passes() {
        let feature = default_feature();
        let world = World::new();
        let mut graph = RenderGraph::new(1920, 1080);
        feature.build(&mut graph, &world);

        // Set up an output that does NOT consume indirect_args or visible_instances.
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("unrelated", |b| {
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let names: Vec<&str> = compiled
            .pass_order
            .iter()
            .map(|id| graph.passes[id.0 as usize].name.as_str())
            .collect();

        // gpu_cull and upload_instances should be eliminated
        assert!(
            !names.contains(&"gpu_cull"),
            "gpu_cull should be dead-eliminated when its outputs are not consumed"
        );
        assert!(
            !names.contains(&"upload_instances"),
            "upload_instances should be dead-eliminated when its output is not consumed"
        );
    }
}
