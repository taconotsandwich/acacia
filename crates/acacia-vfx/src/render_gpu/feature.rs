/// GPU particle render feature: draws each GPU emitter via
/// `draw_indexed_indirect` from its `indirect_args` buffer (spec §10 "Indirect
/// Rendering"). Registered into the active `RenderPipeline` by
/// [`VfxRenderPlugin`](crate::plugin::VfxRenderPlugin) alongside the CPU
/// billboard feature; every GPU emitter in [`GpuParticleState`] is a
/// `backend == Gpu` emitter, so iterating its buffer sets draws exactly those.
///
/// The pass binds the cached [`VfxGpuBillboardPipeline`] (vertex-pull
/// `billboard_gpu.wgsl`), the shared [`VfxViewBuffer`] camera bind group at
/// `@group(0)` (so CPU + GPU billboards share one camera basis), and a per-emitter
/// `@group(1)` bind group over that emitter's in-place particle buffer +
/// compacted `alive_indices`, then issues one `draw_indexed_indirect` per emitter
/// from its GPU-written `indirect_args` (the CPU never reads the alive count).
///
/// COMPILE-VERIFIED ONLY in production (the draw cannot run headless);
/// HARDWARE-VERIFIED by `tests/gpu_render.rs` on a real adapter. Per-particle
/// color/texture authoring is a documented follow-up shared with the CPU path:
/// the GPU spawn kernel initializes `color = vec4(1, 1, 1, 1)`, so GPU particles
/// render as solid-white billboards today.
#[derive(Default)]
pub struct VfxGpuRenderFeature;

impl VfxGpuRenderFeature {
    /// Construct the feature.
    pub fn new() -> Self {
        Self
    }
}

impl RenderFeature for VfxGpuRenderFeature {
    fn id(&self) -> &'static str {
        "acacia::vfx_gpu"
    }

    fn name(&self) -> &str {
        "VFX GPU Particle Renderer"
    }

    fn description(&self) -> &str {
        "Draws GPU particle emitters via indirect draw"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(VFX_COLOR_TARGET.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Color format follows the configured billboard target so the pass
        // attachment matches the cached GPU pipeline (both via
        // `billboard_target_formats`/`billboard_color_format`); depth tracks
        // settings. Identical selection to the CPU billboard feature.
        let (color_format, depth_format) = target_formats(world);

        graph.add_pass("vfx_gpu_particles", move |b| {
            // Composite over whatever earlier features wrote (LoadOp::Load); create
            // the targets if no earlier pass did, matching the CPU billboard pass.
            b.write_color(VFX_COLOR_TARGET, color_format);
            if b.has_resource(VFX_DEPTH_TARGET) {
                b.read_depth(VFX_DEPTH_TARGET);
            } else {
                b.write_depth(VFX_DEPTH_TARGET, depth_format);
            }

            b.set_execute_with_world(move |ctx, world, res| {
                // Required GPU state -> silent no-op if any piece is missing
                // (no device / lazy-init incomplete / no camera). This keeps
                // headless builds and the CPU path unaffected.
                let Some(state) = world.get_resource::<GpuParticleState>() else {
                    return;
                };
                let Some(billboard) = world.get_resource::<VfxGpuBillboardPipeline>() else {
                    return;
                };
                let Some(view) = world.get_resource::<VfxViewBuffer>() else {
                    return;
                };
                if state.emitter_count() == 0 {
                    return;
                }

                // Build each GPU emitter's `@group(1)` bind group up front (the
                // device comes from RenderResources). The bind groups must
                // outlive the draw calls that reference them, so they are kept in
                // this Vec for the whole pass. The particle buffer bound is the
                // IN-PLACE write buffer (`read_write().1`) — the exact buffer
                // sim/compact wrote this frame (no ping-pong; see
                // `record_emitter_frame`), NOT a stale ping buffer.
                let mut draws: Vec<(acacia_gpu::api::BindGroup, &acacia_gpu::api::Buffer)> = Vec::new();
                for (_entity, buffers) in state.iter_emitters() {
                    let particle_buffer = buffers.read_write().1;
                    let bind_group = match res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        label: Some("acacia.particles.gpu.billboard_storage_bg"),
                        layout: &billboard.storage_layout,
                        entries: &[
                            acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: particle_buffer.as_entire_binding(),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 1,
                                resource: buffers.alive_indices.as_entire_binding(),
                            },
                        ],
                    }) {
                        Ok(bind_group) => bind_group,
                        Err(error) => {
                            tracing::warn!(%error, "failed to create VFX GPU draw bind group");
                            continue;
                        }
                    };
                    // `indirect_args` is the GPU-written DrawIndexedIndirect
                    // buffer; its `instance_count` is the compacted alive count
                    // (the CPU never reads it back).
                    draws.push((bind_group, &buffers.indirect_args));
                }

                let pass = ctx.pass();
                pass.set_pipeline(&billboard.pipeline);
                pass.set_vertex_buffer(0, billboard.quad_vertex_buffer.slice(..));
                pass.set_index_buffer(
                    billboard.quad_index_buffer.slice(..),
                    acacia_gpu::api::IndexFormat::Uint16,
                );
                // Shared camera basis: the SAME VfxViewBuffer bind group the CPU
                // billboard uses, so both backends face the camera identically.
                pass.set_bind_group(0, view.bind_group(), &[]);

                for (bind_group, indirect_args) in &draws {
                    pass.set_bind_group(1, bind_group, &[]);
                    // One indirect draw: 6 quad indices, `instance_count` (alive)
                    // instances pulled from the storage buffers via instance_index.
                    pass.draw_indexed_indirect(indirect_args, 0);
                }
            });
        });
    }
}

// ---------------------------------------------------------------------------
// System registration (called by VfxRenderPlugin)
// ---------------------------------------------------------------------------

/// Register the GPU particle orchestration + draw-pipeline lazy-init systems in
/// `PreRender` (after the CPU simulate systems in `Update`, before the render
/// passes). Both are no-ops without a GPU.
///
/// The compute orchestration (`prepare_gpu_particles_system`) drives the
/// spawn->sim->compact dispatches; `prepare_gpu_billboard_pipeline_system`
/// builds the cached draw-side [`VfxGpuBillboardPipeline`] the render feature
/// binds. The shared [`VfxViewBuffer`] (and its `@group(0)` bind group) is built
/// by the CPU render systems (`register_vfx_render_systems`), which
/// `VfxRenderPlugin` registers alongside these.
pub(crate) fn register_vfx_gpu_systems(app: &mut App) {
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_particles_system);
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_billboard_pipeline_system);
}
