//! Ground Truth Ambient Occlusion (GTAO) compute passes.
//!
//! Two passes are registered in the render graph:
//!
//! 1. `"ssao"` – reads `"depth_linear"` and `"normal"`, writes `"ao"` at half
//!    resolution (`R32Float`, scale 0.5).
//! 2. `"ssao_blur"` – reads `"ao"`, writes `"ao_blurred"` at half resolution
//!    (`R32Float`, scale 0.5).

mod resources;

use acacia_core::{SettingBlock, SettingSchema};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{f32_field, setting_f32, setting_u32, u32_field};
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, BindingResource};
use acacia_gpu::{GpuDevice, StreamedBuffer};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath};
use acacia_rhi::{BufferUsages, TextureViewDescriptor};

use crate::SsaoConfig;
use crate::pipeline_cache::PostPipelineCell;
use crate::ssao_temporal::{DISOCCLUSION_TOLERANCE, SsaoTemporalState};
use crate::uniforms::{SsaoParamsGpu, SsaoTemporalParamsGpu};

use self::resources::{
    SsaoComputePipeline, SsaoPipelines, SsaoShaderPackages, active_camera_projection, run_r32_copy,
    ssao_history_copy_pipeline, ssao_pipelines, ssao_temporal_pipeline,
};

/// Ground Truth Ambient Occlusion render feature.
///
/// Adds two compute passes to the render graph: the main SSAO pass and a
/// bilateral blur pass. The output `"ao_blurred"` is a half-resolution
/// single-channel texture ready for consumption by the lighting/composite pass.
pub struct AcaciaSsaoFeature {
    config: SsaoConfig,
    /// Build-once cache for the SSAO + blur compute pipelines, shared by both
    /// per-frame execute closures. Keyed on the `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsaoPipelines>>,
    temporal_pipeline: Arc<PostPipelineCell<SsaoComputePipeline>>,
    history_copy_pipeline: Arc<PostPipelineCell<SsaoComputePipeline>>,
    params: StreamedBuffer,
    temporal_params: StreamedBuffer,
}

impl AcaciaSsaoFeature {
    pub fn new() -> Self {
        Self::with_config(SsaoConfig::default())
    }

    pub fn with_config(config: SsaoConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
            temporal_pipeline: PostPipelineCell::new(),
            history_copy_pipeline: PostPipelineCell::new(),
            params: StreamedBuffer::new("ssao_params_buf", BufferUsages::UNIFORM),
            temporal_params: StreamedBuffer::new("ssao_temporal_params_buf", BufferUsages::UNIFORM),
        }
    }
}

impl Default for AcaciaSsaoFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaSsaoFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ssao"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterGBuffer)
    }

    fn order(&self) -> i32 {
        200
    }

    fn name(&self) -> &str {
        "SSAO"
    }

    fn description(&self) -> &str {
        "Ground Truth Ambient Occlusion with bilateral blur"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let vp_width = graph.viewport_width();
            let vp_height = graph.viewport_height();
            let radius = self.config.radius;
            let bias = self.config.bias;
            let sample_count = self.config.sample_count;
            let history_weight = self.config.history_weight;
            let shader_packages = Arc::new(SsaoShaderPackages::from_world(world));

            // Half-resolution dimensions for dispatch.
            let half_width = vp_width.div_ceil(2);
            let half_height = vp_height.div_ceil(2);

            // Temporal accumulation keeps its state in the history of the camera
            // view being rendered. A graph built outside a view has no state and
            // uses the non-temporal SSAO path.
            //
            // The state gates history *population* (seeding next frame). It runs
            // even on the view's very first frame, but only writes the persistent
            // history textures, never `ao`/`ao_blurred`.
            //
            // `use_temporal` additionally gates the temporal-*resolve* pass, which
            // only runs when the view's history holds the frame before at the
            // current viewport size. On a view's first frame (or after a resize)
            // there is none, so the resolve is skipped and `ao_blurred` is produced
            // straight from `ao`.
            let (temporal_state, use_temporal) = SsaoTemporalState::of_view(world, vp_width, vp_height);
            let has_state = temporal_state.is_some();

            // Name of the resolved-AO texture the blur pass consumes (and that the
            // history copy snapshots for next frame): `ao_accum` when the temporal
            // resolve runs, otherwise `ao`.
            let resolved_name = if use_temporal { "ao_accum" } else { "ao" };

            // --- Pass 1: SSAO ---
            let main_cell = Arc::clone(&self.pipelines);
            let main_shaders = Arc::clone(&shader_packages);
            let params_stream = self.params.clone();
            graph.add_compute_pass("ssao", move |b| {
                let depth_id = b.read("depth_linear");
                let normal_id = b.read("normal");
                let ao_id = b.write_color_scaled("ao", acacia_rhi::TextureFormat::R32Float, 0.5);
                b.set_compute_execute_with_world(move |ctx, world, res| {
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

                    let device = res.gpu;
                    let (proj, inv_proj, view) = active_camera_projection(world);

                    // Build (once) or fetch the cached SSAO pipelines. The kernel
                    // variant is the only pipeline determinant, so the bundle is
                    // keyed on the device's f16 support.
                    let Ok(pipelines) = ssao_pipelines(&main_cell, device, &main_shaders) else {
                        return;
                    };

                    // Create the uniform buffer from the feature's explicit SSAO settings.
                    let params = SsaoParamsGpu {
                        inv_proj,
                        proj,
                        view,
                        radius,
                        bias,
                        sample_count,
                        viewport_size: [vp_width as f32, vp_height as f32].into(),
                        _padding: glam::Vec2::ZERO,
                    };
                    let Ok(uniform_buffer) = params_stream.write(device, &params.encode(), |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    }) else {
                        return;
                    };

                    let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("ssao_bg"),
                        layout: &pipelines.main_layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(depth_view),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::TextureView(normal_view),
                            },
                            BindGroupEntry {
                                binding: 2,
                                resource: BindingResource::TextureView(ao_view),
                            },
                            BindGroupEntry {
                                binding: 3,
                                resource: uniform_buffer.as_entire_binding(),
                            },
                        ],
                    }) else {
                        return;
                    };

                    let wg_x = half_width.div_ceil(8);
                    let wg_y = half_height.div_ceil(8);

                    let pass = ctx.pass();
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
            if let Some(state) = temporal_state.clone().filter(|_| use_temporal) {
                let temporal_shaders = Arc::clone(&shader_packages);
                let temporal_cell = Arc::clone(&self.temporal_pipeline);
                let temporal_stream = self.temporal_params.clone();
                graph.add_compute_pass("ssao_temporal", |b| {
                    let ao_id = b.read("ao");
                    let depth_id = b.read("depth_linear");
                    let accum_id = b.write_color_scaled("ao_accum", acacia_rhi::TextureFormat::R32Float, 0.5);
                    b.set_compute_execute_with_world(move |ctx, world, res| {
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

                        let device = res.gpu;
                        let Ok((ao_history, prev_depth)) = state.ensure_size(device, vp_width, vp_height) else {
                            return;
                        };
                        let history_view = ao_history.create_view(&TextureViewDescriptor::default());
                        let prev_depth_view = prev_depth.create_view(&TextureViewDescriptor::default());

                        let (proj, inv_proj, view) = active_camera_projection(world);
                        let _ = inv_proj;
                        let view_proj = proj * view;
                        let inv_view_proj = view_proj.inverse();
                        let prev_view_proj = state.prev_view_proj();
                        let inv_prev_view_proj = prev_view_proj.inverse();

                        let params = SsaoTemporalParamsGpu {
                            view_proj,
                            inv_view_proj,
                            prev_view_proj,
                            inv_prev_view_proj,
                            viewport_size: [vp_width as f32, vp_height as f32].into(),
                            history_weight,
                            depth_reject: DISOCCLUSION_TOLERANCE,
                        };
                        let written = temporal_stream.write(device, &params.encode(), |buffer, bytes| {
                            ctx.write_buffer(buffer, 0, bytes);
                        });
                        let Ok(uniform_buffer) = written else {
                            return;
                        };

                        let Some(temporal_package) = temporal_shaders.temporal.as_ref() else {
                            return;
                        };
                        let Ok(pipeline) = ssao_temporal_pipeline(&temporal_cell, device, temporal_package) else {
                            return;
                        };

                        let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("ssao_temporal_bg"),
                            layout: &pipeline.layout,
                            entries: &[
                                BindGroupEntry {
                                    binding: 0,
                                    resource: BindingResource::TextureView(ao_view),
                                },
                                BindGroupEntry {
                                    binding: 1,
                                    resource: BindingResource::TextureView(depth_view),
                                },
                                BindGroupEntry {
                                    binding: 2,
                                    resource: BindingResource::TextureView(&history_view),
                                },
                                BindGroupEntry {
                                    binding: 3,
                                    resource: BindingResource::TextureView(&prev_depth_view),
                                },
                                BindGroupEntry {
                                    binding: 4,
                                    resource: BindingResource::TextureView(accum_view),
                                },
                                BindGroupEntry {
                                    binding: 5,
                                    resource: uniform_buffer.as_entire_binding(),
                                },
                            ],
                        }) else {
                            return;
                        };

                        let wg_x = half_width.div_ceil(8);
                        let wg_y = half_height.div_ceil(8);

                        let pass = ctx.pass();
                        pass.set_pipeline(&pipeline.pipeline);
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
            let history_copy_cell = Arc::clone(&self.history_copy_pipeline);
            let blur_shaders = Arc::clone(&shader_packages);
            graph.add_compute_pass("ssao_blur", move |b| {
                let ao_id = b.read(resolved_name);
                // When temporal accumulation is enabled, the blur pass also captures
                // this frame's depth into the persistent `prev_depth` for next
                // frame. Declaring the read keeps `depth_linear` alive (and ordered
                // before the blur) so the capture samples a valid texture. This edge
                // is only added when the view holds a temporal state.
                let depth_id = has_state.then(|| b.read("depth_linear"));
                let blurred_id = b.write_color_scaled("ao_blurred", acacia_rhi::TextureFormat::R32Float, 0.5);
                b.set_compute_execute_with_world(move |ctx, world, res| {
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

                    let device = res.gpu;

                    // Reuse the cached bundle (built by the ssao pass, which runs
                    // first in graph order). The blur pipeline has no variable
                    // determinant, but it shares this feature's key.
                    let Ok(pipelines) = ssao_pipelines(&blur_cell, device, &blur_shaders) else {
                        return;
                    };

                    let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("ssao_blur_bg"),
                        layout: &pipelines.blur_layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(ao_view),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: BindingResource::TextureView(blurred_view),
                            },
                        ],
                    }) else {
                        return;
                    };

                    let wg_x = half_width.div_ceil(8);
                    let wg_y = half_height.div_ceil(8);

                    let pass = ctx.pass();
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
                    if let Some(state) = &temporal_state {
                        let Ok((ao_history, prev_depth)) = state.ensure_size(device, vp_width, vp_height) else {
                            return;
                        };
                        let history_view = ao_history.create_view(&TextureViewDescriptor::default());
                        let Some(history_copy_package) = blur_shaders.history_copy.as_ref() else {
                            return;
                        };
                        let Ok(copy_pipeline) =
                            ssao_history_copy_pipeline(&history_copy_cell, device, history_copy_package)
                        else {
                            return;
                        };
                        if run_r32_copy(
                            device,
                            ctx.pass(),
                            ao_view,
                            &history_view,
                            half_width,
                            half_height,
                            &copy_pipeline,
                        )
                        .is_err()
                        {
                            return;
                        }

                        // Capture current depth into prev_depth for next frame.
                        if let Some(depth_id) = depth_id
                            && let Some(depth_handle) = res.allocations.texture_handle(depth_id)
                            && let Ok(depth_view) = res.textures.view(depth_handle)
                        {
                            let prev_depth_view = prev_depth.create_view(&TextureViewDescriptor::default());
                            if run_r32_copy(
                                device,
                                ctx.pass(),
                                depth_view,
                                &prev_depth_view,
                                vp_width,
                                vp_height,
                                &copy_pipeline,
                            )
                            .is_err()
                            {
                                return;
                            }
                        }

                        let (proj, _inv_proj, view) = active_camera_projection(world);
                        state.record_history(proj * view);
                    }
                });
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaSsaoFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ao_blurred".into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if !self.is_active() || !self.draws_in_output(world) {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let packages = SsaoShaderPackages::from_world(world);
        ssao_pipelines(&self.pipelines, &gpu, &packages)?;
        let temporal = packages
            .temporal
            .as_ref()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked SSAO temporal shader package is missing",
            ))?;
        ssao_temporal_pipeline(&self.temporal_pipeline, &gpu, temporal)?;
        let history_copy =
            packages
                .history_copy
                .as_ref()
                .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                    "baked SSAO history-copy shader package is missing",
                ))?;
        ssao_history_copy_pipeline(&self.history_copy_pipeline, &gpu, history_copy)?;
        Ok(())
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                f32_field("radius", 0.5, Some(0.0), None),
                f32_field("bias", 0.025, Some(0.0), None),
                u32_field("sample_count", 32, 0, None),
            ],
        )
        .expect("SSAO settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = SsaoConfig {
            radius: setting_f32(settings, "radius")?,
            bias: setting_f32(settings, "bias")?,
            sample_count: setting_u32(settings, "sample_count")?,
            ..SsaoConfig::default()
        };
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/ssao/mod.rs"]
mod tests;
