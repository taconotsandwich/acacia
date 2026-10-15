/// GPU particle render feature: draws each GPU emitter via
/// `draw_indexed_indirect` from its `indirect_args` buffer (spec §10 "Indirect
/// Rendering"). Registered into the active `RenderPipeline` by
/// [`VfxRenderPlugin`](crate::plugin::VfxRenderPlugin) alongside the CPU
/// billboard feature; every GPU emitter in [`GpuParticleState`] is a
/// `backend == Gpu` emitter, so iterating its buffer sets draws exactly those.
///
/// The pass binds the cached [`VfxGpuBillboardPipeline`] (vertex-pull
/// `billboard_gpu.wgsl`), the shared [`VfxViewBuffer`] camera bind group at
/// `@group(0)` (so CPU + GPU billboards share one camera basis), a per-emitter
/// `@group(1)` bind group over that emitter's in-place particle buffer +
/// compacted `alive_indices`, and the emitter effect's authored particle texture
/// at `@group(2)` (the same cached bind group the CPU billboard binds at its
/// `@group(1)`), then issues one `draw_indexed_indirect` per emitter from its
/// GPU-written `indirect_args` (the CPU never reads the alive count).
///
/// COMPILE-VERIFIED ONLY (the draw cannot run headless). Per-particle color
/// authoring on this backend is a documented follow-up: the GPU spawn kernel
/// initializes `color = vec4(1, 1, 1, 1)`, so an untextured GPU emitter still
/// renders as solid-white billboards.
pub struct VfxGpuRenderFeature {
    /// Graph resource the pass writes its color attachment into: the same
    /// target the CPU billboard pass writes, so both backends composite into
    /// one image with one color format.
    target: std::borrow::Cow<'static, str>,
}

impl Default for VfxGpuRenderFeature {
    fn default() -> Self {
        Self {
            target: VFX_COLOR_TARGET.into(),
        }
    }
}

/// The authored particle texture a GPU emitter's draw binds at `@group(2)`.
///
/// The GPU backend deliberately has no per-emitter CPU prep to carry the id
/// through (the CPU never touches its particles), so the draw resolves the
/// emitter's effect the same way the CPU instance prep does. `None` — the shared
/// default 1x1 white — when the entity has no emitter component, its effect has
/// not resolved, or the effect authored no texture.
fn gpu_emitter_texture(world: &World, entity: Entity) -> Option<AssetId> {
    let emitter = world.get_component::<ParticleSystem3D>(entity)?;
    resolve_effect_texture(world, emitter.effect)
}

impl VfxGpuRenderFeature {
    /// Construct the feature writing the default swapchain graph output.
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct the feature writing a specific graph color target. Use the
    /// same target as the CPU [`VfxBillboardFeature`](crate::render::VfxBillboardFeature)
    /// and its [`VfxBillboardTarget`] so the GPU pipeline's color format matches
    /// the attachment.
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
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
        vec![PipelineSlot::Color(self.target.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Color format follows this pass's target exactly like the CPU
        // billboard feature, and the cached GPU pipeline is built for the
        // configured `VfxBillboardTarget` (`billboard_target_formats`), which
        // the plugin keeps equal to this target. Depth tracks settings.
        let color_format = billboard_color_format(world, &self.target);
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .depth_format;
        let target = self.target.clone();

        graph.add_pass("vfx_gpu_particles", move |b| {
            // Composite over whatever earlier features wrote (LoadOp::Load); create
            // the targets if no earlier pass did, matching the CPU billboard pass.
            b.write_color(&target, color_format);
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
                // The CPU billboard's cached resources own the particle texture
                // bind groups (and the default 1x1 white) this pipeline's
                // `@group(2)` needs; both are registered by the same plugin.
                let Some(resources) = world.get_resource::<VfxRenderResources>() else {
                    return;
                };
                if state.emitter_count() == 0 {
                    return;
                }

                // Build each GPU emitter's `@group(1)` bind group up front (the
                // device comes from RenderResources). The bind groups must
                // outlive the draw calls that reference them, so they are kept in
                // this Vec for the whole pass. The particle buffer bound is the
                // one in-place buffer sim/compact wrote this frame.
                let mut draws: Vec<(
                    acacia_gpu::api::BindGroup,
                    &acacia_gpu::api::BindGroup,
                    &acacia_gpu::api::Buffer,
                )> = Vec::new();
                let camera_mask = crate::render::vfx_camera_mask_3d(world);
                for (entity, buffers) in state.iter_emitters_sorted() {
                    // A disabled or inactive emitter keeps its buffers, frozen,
                    // but draws nothing, and neither does one on a layer the
                    // particle camera does not show (the CPU prep skips both
                    // the same way).
                    if !world.is_active_in_hierarchy(entity)
                        || !world.is_component_enabled::<ParticleSystem3D>(entity)
                        || !crate::render::emitter_on_camera_layers(world, entity, camera_mask)
                    {
                        continue;
                    }
                    let particle_buffer = &buffers.particles;
                    let bind_group =
                        match res
                            .gpu
                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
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
                    draws.push((
                        bind_group,
                        resources.texture_bind_group(gpu_emitter_texture(world, entity)),
                        &buffers.indirect_args,
                    ));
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

                for (storage_bind_group, texture_bind_group, indirect_args) in &draws {
                    pass.set_bind_group(1, storage_bind_group, &[]);
                    // The emitter effect's authored particle texture (default
                    // 1x1 white when it authored none, or while it loads).
                    pass.set_bind_group(2, *texture_bind_group, &[]);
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
