//! Ground Truth Ambient Occlusion (GTAO) compute passes.
//!
//! Two passes are registered in the render graph:
//!
//! 1. `"ssao"` – reads `"depth_linear"` and `"normal"`, writes `"ao"` at half
//!    resolution (`R32Float`, scale 0.5).
//! 2. `"ssao_blur"` – reads `"ao"`, writes `"ao_blurred"` at half resolution
//!    (`R32Float`, scale 0.5).

use std::sync::Arc;

use acacia_ecs::{GlobalTransform3D, World};
use acacia_render::camera::Camera3D;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::ssao_temporal::{SsaoTemporalState, DISOCCLUSION_TOLERANCE};
use crate::SsaoConfig;

include!("ssao/resources.rs");

/// Ground Truth Ambient Occlusion render feature.
///
/// Adds two compute passes to the render graph: the main SSAO pass and a
/// bilateral blur pass. The output `"ao_blurred"` is a half-resolution
/// single-channel texture ready for consumption by the lighting/composite pass.
pub struct SsaoFeature {
    config: SsaoConfig,
    /// Build-once cache for the SSAO + blur compute pipelines, shared by both
    /// per-frame execute closures. Keyed on the `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsaoPipelines>>,
}

impl SsaoFeature {
    pub fn new() -> Self {
        Self {
            config: SsaoConfig::default(),
            pipelines: PostPipelineCell::new(),
        }
    }

    pub fn with_config(config: SsaoConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
        }
    }
}

impl Default for SsaoFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for SsaoFeature {
    fn id(&self) -> &'static str {
        "acacia::ssao"
    }

    fn name(&self) -> &str {
        "SSAO"
    }

    fn description(&self) -> &str {
        "Ground Truth Ambient Occlusion with bilateral blur"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ao_blurred".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let vp_width = graph.viewport_width();
        let vp_height = graph.viewport_height();
        let radius = self.config.radius;
        let bias = self.config.bias;
        let sample_count = self.config.sample_count;
        let history_weight = self.config.history_weight;

        // Half-resolution dimensions for dispatch.
        let half_width = vp_width.div_ceil(2);
        let half_height = vp_height.div_ceil(2);

        // Temporal accumulation is opt-in via the `SsaoTemporalState` resource.
        // Without that resource, the graph uses the non-temporal SSAO path.
        //
        // `has_state` gates history *population* (seeding next frame). It runs
        // even on the very first frame, but only writes the persistent history
        // textures, never `ao`/`ao_blurred`.
        //
        // `use_temporal` additionally gates the temporal-*resolve* pass, which
        // only runs when a valid prior-frame history exists at the current
        // viewport size. On the first frame (or after a resize) there is no
        // valid history, so the resolve is skipped and `ao_blurred` is produced
        // straight from `ao`.
        let has_state = world.get_resource::<SsaoTemporalState>().is_some();
        let use_temporal = world
            .get_resource::<SsaoTemporalState>()
            .map(|state| {
                let bs = state.build_state();
                bs.has_history && bs.width == vp_width && bs.height == vp_height
            })
            .unwrap_or(false);

        // Name of the resolved-AO texture the blur pass consumes (and that the
        // history copy snapshots for next frame): `ao_accum` when the temporal
        // resolve runs, otherwise `ao`.
        let resolved_name = if use_temporal { "ao_accum" } else { "ao" };

        // --- Pass 1: SSAO ---
        let main_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssao", move |b| {
            b.read("depth_linear");
            b.read("normal");
            b.write_color_scaled("ao", wgpu::TextureFormat::R32Float, 0.5);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                // Resolve resource handles.
                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("ssao: depth_linear resource not found");
                    return;
                };
                let Some(&normal_id) = res.resource_names.get("normal") else {
                    tracing::warn!("ssao: normal resource not found");
                    return;
                };
                let Some(&ao_id) = res.resource_names.get("ao") else {
                    tracing::warn!("ssao: ao resource not found");
                    return;
                };
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    tracing::warn!("ssao: depth_linear texture handle missing");
                    return;
                };
                let Some(normal_handle) = res.allocations.texture_handle(normal_id) else {
                    tracing::warn!("ssao: normal texture handle missing");
                    return;
                };
                let Some(ao_handle) = res.allocations.texture_handle(ao_id) else {
                    tracing::warn!("ssao: ao texture handle missing");
                    return;
                };
                let Ok(depth_view) = res.textures.view(depth_handle) else {
                    tracing::warn!("ssao: depth_linear texture view failed");
                    return;
                };
                let Ok(normal_view) = res.textures.view(normal_handle) else {
                    tracing::warn!("ssao: normal texture view failed");
                    return;
                };
                let Ok(ao_view) = res.textures.view(ao_handle) else {
                    tracing::warn!("ssao: ao texture view failed");
                    return;
                };

                let device = res.gpu.device();
                let (proj, inv_proj, view) = active_camera_projection(world);

                // Build (once) or fetch the cached SSAO pipelines. The kernel
                // variant is the only pipeline determinant, so the bundle is
                // keyed on the device's f16 support.
                let pipelines = main_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsaoPipelines::build(device, res.gpu.supports_f16()),
                );

                // Create the uniform buffer from the feature's explicit SSAO settings.
                let params = SsaoParamsGpu {
                    inv_proj: inv_proj.to_cols_array(),
                    proj: proj.to_cols_array(),
                    view: view.to_cols_array(),
                    radius,
                    bias,
                    sample_count,
                    _pad0: 0,
                    viewport_size: [vp_width as f32, vp_height as f32],
                    _padding: [0.0; 2],
                };
                let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("ssao_params_buf"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssao_bg"),
                    layout: &pipelines.main_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(depth_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(normal_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(ao_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: uniform_buffer.as_entire_binding(),
                        },
                    ],
                });

                let wg_x = half_width.div_ceil(8);
                let wg_y = half_height.div_ceil(8);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.main_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "ssao: dispatched {}x{} workgroups ({}x{} half-res pixels)",
                    wg_x,
                    wg_y,
                    half_width,
                    half_height,
                );
            });
        });

        // --- Pass 2: Temporal resolve (only with valid prior-frame history) ---
        if use_temporal {
            graph.add_compute_pass("ssao_temporal", |b| {
                b.read("ao");
                b.read("depth_linear");
                b.write_color_scaled("ao_accum", wgpu::TextureFormat::R32Float, 0.5);
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    let Some(state) = world.get_resource::<SsaoTemporalState>() else {
                        tracing::warn!("ssao_temporal: temporal state missing");
                        return;
                    };
                    let Some(&ao_id) = res.resource_names.get("ao") else {
                        tracing::warn!("ssao_temporal: ao resource not found");
                        return;
                    };
                    let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                        tracing::warn!("ssao_temporal: depth_linear resource not found");
                        return;
                    };
                    let Some(&accum_id) = res.resource_names.get("ao_accum") else {
                        tracing::warn!("ssao_temporal: ao_accum resource not found");
                        return;
                    };
                    let Some(ao_handle) = res.allocations.texture_handle(ao_id) else {
                        tracing::warn!("ssao_temporal: ao texture handle missing");
                        return;
                    };
                    let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                        tracing::warn!("ssao_temporal: depth_linear texture handle missing");
                        return;
                    };
                    let Some(accum_handle) = res.allocations.texture_handle(accum_id) else {
                        tracing::warn!("ssao_temporal: ao_accum texture handle missing");
                        return;
                    };
                    let Ok(ao_view) = res.textures.view(ao_handle) else {
                        tracing::warn!("ssao_temporal: ao texture view failed");
                        return;
                    };
                    let Ok(depth_view) = res.textures.view(depth_handle) else {
                        tracing::warn!("ssao_temporal: depth_linear texture view failed");
                        return;
                    };
                    let Ok(accum_view) = res.textures.view(accum_handle) else {
                        tracing::warn!("ssao_temporal: ao_accum texture view failed");
                        return;
                    };

                    let device = res.gpu.device();
                    let (ao_history, prev_depth) = state.ensure_size(device, vp_width, vp_height);
                    let history_view =
                        ao_history.create_view(&wgpu::TextureViewDescriptor::default());
                    let prev_depth_view =
                        prev_depth.create_view(&wgpu::TextureViewDescriptor::default());

                    let (proj, inv_proj, view) = active_camera_projection(world);
                    let _ = inv_proj;
                    let view_proj = proj * view;
                    let inv_view_proj = view_proj.inverse();
                    let prev_view_proj = state.prev_view_proj();
                    let inv_prev_view_proj = prev_view_proj.inverse();

                    let params = SsaoTemporalParamsGpu {
                        view_proj: view_proj.to_cols_array(),
                        inv_view_proj: inv_view_proj.to_cols_array(),
                        prev_view_proj: prev_view_proj.to_cols_array(),
                        inv_prev_view_proj: inv_prev_view_proj.to_cols_array(),
                        viewport_size: [vp_width as f32, vp_height as f32],
                        history_weight,
                        depth_reject: DISOCCLUSION_TOLERANCE,
                    };
                    let uniform_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("ssao_temporal_params_buf"),
                            contents: bytemuck::bytes_of(&params),
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        });

                    let bind_group_layout =
                        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: Some("ssao_temporal_bgl"),
                            entries: &[
                                sampled_tex_entry(0),
                                sampled_tex_entry(1),
                                sampled_tex_entry(2),
                                sampled_tex_entry(3),
                                wgpu::BindGroupLayoutEntry {
                                    binding: 4,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::StorageTexture {
                                        access: wgpu::StorageTextureAccess::WriteOnly,
                                        format: wgpu::TextureFormat::R32Float,
                                        view_dimension: wgpu::TextureViewDimension::D2,
                                    },
                                    count: None,
                                },
                                wgpu::BindGroupLayoutEntry {
                                    binding: 5,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::Buffer {
                                        ty: wgpu::BufferBindingType::Uniform,
                                        has_dynamic_offset: false,
                                        min_binding_size: None,
                                    },
                                    count: None,
                                },
                            ],
                        });

                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("ssao_temporal_bg"),
                        layout: &bind_group_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(ao_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(&history_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&prev_depth_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::TextureView(accum_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: uniform_buffer.as_entire_binding(),
                            },
                        ],
                    });

                    let pipeline_layout =
                        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: Some("ssao_temporal_layout"),
                            bind_group_layouts: &[Some(&bind_group_layout)],
                            immediate_size: 0,
                        });

                    let shader_source =
                        include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssao_temporal.wgsl"));
                    let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("ssao_temporal_shader"),
                        source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                    });

                    let pipeline =
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some("ssao_temporal_pipeline"),
                            layout: Some(&pipeline_layout),
                            module: &shader_module,
                            entry_point: Some("cs_main"),
                            compilation_options: Default::default(),
                            cache: None,
                        });

                    let wg_x = half_width.div_ceil(8);
                    let wg_y = half_height.div_ceil(8);

                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(wg_x, wg_y, 1);

                    tracing::trace!(
                        "ssao_temporal: dispatched {}x{} workgroups ({}x{} half-res pixels)",
                        wg_x,
                        wg_y,
                        half_width,
                        half_height,
                    );
                });
            });
        }

        // --- Pass 3: Bilateral blur ---
        // Reads the resolved AO (`ao_accum` when the temporal resolve ran,
        // otherwise `ao`) and produces the final `ao_blurred`. The blur shader
        // and its output are shared by both paths.
        let blur_cell = Arc::clone(&self.pipelines);
        graph.add_compute_pass("ssao_blur", move |b| {
            b.read(resolved_name);
            // When temporal accumulation is enabled, the blur pass also captures
            // this frame's depth into the persistent `prev_depth` for next
            // frame. Declaring the read keeps `depth_linear` alive (and ordered
            // before the blur) so the capture samples a valid texture. This edge
            // is only added when the temporal state resource exists.
            if has_state {
                b.read("depth_linear");
            }
            b.write_color_scaled("ao_blurred", wgpu::TextureFormat::R32Float, 0.5);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(&ao_id) = res.resource_names.get(resolved_name) else {
                    tracing::warn!("ssao_blur: {resolved_name} resource not found");
                    return;
                };
                let Some(&blurred_id) = res.resource_names.get("ao_blurred") else {
                    tracing::warn!("ssao_blur: ao_blurred resource not found");
                    return;
                };
                let Some(ao_handle) = res.allocations.texture_handle(ao_id) else {
                    tracing::warn!("ssao_blur: {resolved_name} texture handle missing");
                    return;
                };
                let Some(blurred_handle) = res.allocations.texture_handle(blurred_id) else {
                    tracing::warn!("ssao_blur: ao_blurred texture handle missing");
                    return;
                };
                let Ok(ao_view) = res.textures.view(ao_handle) else {
                    tracing::warn!("ssao_blur: {resolved_name} texture view failed");
                    return;
                };
                let Ok(blurred_view) = res.textures.view(blurred_handle) else {
                    tracing::warn!("ssao_blur: ao_blurred texture view failed");
                    return;
                };

                let device = res.gpu.device();

                // Reuse the cached bundle (built by the ssao pass, which runs
                // first in graph order). The blur pipeline has no variable
                // determinant, but it shares this feature's key.
                let pipelines = blur_cell.get_or_build(
                    PostPipelineKey::variant_only(res.gpu.supports_f16()),
                    || SsaoPipelines::build(device, res.gpu.supports_f16()),
                );

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ssao_blur_bg"),
                    layout: &pipelines.blur_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(ao_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(blurred_view),
                        },
                    ],
                });

                let wg_x = half_width.div_ceil(8);
                let wg_y = half_height.div_ceil(8);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipelines.blur_pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "ssao_blur: dispatched {}x{} workgroups ({}x{} half-res pixels)",
                    wg_x,
                    wg_y,
                    half_width,
                    half_height,
                );

                // History population for the next frame. This runs AFTER the
                // temporal-resolve pass (which already consumed last frame's
                // `prev_depth`/`ao_history`), so it is safe to overwrite them now:
                //   * resolved AO that fed the blur (`ao_view`) -> `ao_history`
                //   * this frame's depth (`depth_linear`)        -> `prev_depth`
                // then record the current view-projection and flag history valid.
                // Both copies write only the persistent textures, never the blur
                // output `ao_blurred`, so single-frame output stays byte-identical.
                if has_state {
                    if let Some(state) = world.get_resource::<SsaoTemporalState>() {
                        let (ao_history, prev_depth) =
                            state.ensure_size(device, vp_width, vp_height);
                        let history_view =
                            ao_history.create_view(&wgpu::TextureViewDescriptor::default());
                        run_r32_copy(
                            device,
                            ctx.wgpu_pass(),
                            ao_view,
                            &history_view,
                            half_width,
                            half_height,
                        );

                        // Capture current depth into prev_depth for next frame.
                        if let Some(&depth_id) = res.resource_names.get("depth_linear") {
                            if let Some(depth_handle) = res.allocations.texture_handle(depth_id) {
                                if let Ok(depth_view) = res.textures.view(depth_handle) {
                                    let prev_depth_view = prev_depth
                                        .create_view(&wgpu::TextureViewDescriptor::default());
                                    run_r32_copy(
                                        device,
                                        ctx.wgpu_pass(),
                                        depth_view,
                                        &prev_depth_view,
                                        vp_width,
                                        vp_height,
                                    );
                                }
                            }
                        }

                        let (proj, _inv_proj, view) = active_camera_projection(world);
                        state.record_history(proj * view);
                    }
                }
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

#[cfg(test)]
#[cfg(test)]
mod tests;
