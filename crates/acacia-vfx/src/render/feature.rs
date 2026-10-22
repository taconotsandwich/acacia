// ---------------------------------------------------------------------------
// Render feature
// ---------------------------------------------------------------------------

/// The particle render feature. Registered into the active `RenderPipeline`
/// by `VfxRenderPlugin`. Adds the `vfx_billboard` pass which composites every
/// emitter's billboards, ribbons and meshes, CPU and GPU, into the configured
/// color target, each with its effect's blend mode, depth-tested against the
/// scene depth. With a GPU emitter colliding with the scene depth, a compute
/// pass before it runs the collisions.
///
/// By default the pass writes the always-imported graph output (the swapchain,
/// [`VFX_COLOR_TARGET`]) so particles are visible in a pure-2D pipeline that
/// has no `acacia-material` tonemap/composite stage to read
/// an `"hdr"` texture back to the screen. Use [`Self::with_target`] with
/// [`VFX_HDR_COLOR_TARGET`] to slot the pass into a 3D HDR chain instead.
///
/// The configured target must be recorded in a [`VfxBillboardTarget`] resource
/// so the cached-pipeline lazy-init builds a pipeline whose color format
/// matches the attachment; `VfxRenderPlugin` keeps the two in sync.
pub struct VfxBillboardFeature {
    /// Graph resource the `vfx_billboard` pass writes its color attachment into.
    target: std::borrow::Cow<'static, str>,
}

impl Default for VfxBillboardFeature {
    fn default() -> Self {
        Self {
            target: VFX_COLOR_TARGET.into(),
        }
    }
}

impl VfxBillboardFeature {
    /// Construct the feature writing the default swapchain graph output.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct the feature writing a specific graph color target (e.g.
    /// [`VFX_HDR_COLOR_TARGET`] for a 3D HDR pipeline). Insert a matching
    /// [`VfxBillboardTarget`] so the cached pipeline's color format agrees.
    #[cfg(test)]
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }

    /// The graph color target this feature writes.
    pub fn target(&self) -> &str {
        &self.target
    }
}

impl RenderFeature for VfxBillboardFeature {
    fn id(&self) -> &'static str {
        "acacia::vfx_billboard"
    }

    fn name(&self) -> &str {
        "VFX Billboard Renderer"
    }

    fn description(&self) -> &str {
        "Draws particle emitters (CPU and GPU) with their effects' render modes"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        // Depth-test against the scene depth produced by the geometry passes.
        vec![PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Color format follows the configured target so the pass attachment
        // matches the cached pipeline the lazy-init built (keyed off the same
        // target via `VfxBillboardTarget`). Depth always tracks settings.
        let color_format = billboard_color_format(world, &self.target);
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .depth_format;
        let target = self.target.clone();

        // GPU particles collide with the scene depth before they draw.
        #[cfg(any(feature = "particles2d", feature = "particles3d"))]
        crate::render_gpu::add_depth_collision_pass(graph, world);

        graph.add_pass("vfx_billboard", move |b| {
            // Composite over whatever earlier features wrote into the color
            // target (LoadOp::Load). If no earlier pass created it (pure-
            // particle pipeline), we create it here.
            b.write_color(&target, color_format);
            // Depth-test (read) when an earlier pass already produced depth;
            // otherwise create it so the pass has a depth attachment that
            // matches the pipeline's depth-stencil state.
            if b.has_resource(VFX_DEPTH_TARGET) {
                b.read_depth(VFX_DEPTH_TARGET);
            } else {
                b.write_depth(VFX_DEPTH_TARGET, depth_format);
            }

            b.set_execute_with_world(move |ctx, world, res| {
                // Required resources — silently no-op if any are missing
                // (lazy init not complete, no camera, etc.).
                let Some(resources) = world.get_resource::<VfxRenderResources>() else {
                    return;
                };
                let Some(view) = world.get_resource::<VfxViewBuffer>() else {
                    return;
                };
                if !resources.has_draws() {
                    return;
                }
                #[cfg(any(feature = "particles2d", feature = "particles3d"))]
                let gpu_state = world.get_resource::<GpuParticleState>();

                let _ = res; // RenderResources unused: all GPU state is cached.
                let pass = ctx.pass();
                // One loop in draw order, so sorting order and back-to-front
                // emitter sorting hold across billboards, ribbons and meshes,
                // CPU and GPU emitters alike. The pipeline only changes when
                // the shape or blend does.
                let mut bound: Option<(PipelineShape, BlendMode)> = None;
                for &key in &resources.draw_order {
                    let view_bind_group: &acacia_gpu::api::BindGroup = match key.view {
                        #[cfg(feature = "particles3d")]
                        VfxEmitterView::ThreeD => view.bind_group(),
                        #[cfg(feature = "particles2d")]
                        VfxEmitterView::TwoD => view.bind_group_2d(),
                    };
                    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
                    if let Some(entry) = resources.gpu_draws.get(&key) {
                        if let Some(state) = gpu_state.as_deref() {
                            draw_gpu_pool(pass, &resources, view_bind_group, state, key, entry);
                            bound = None;
                        }
                        continue;
                    }
                    let Some(entry) = resources.emitter_instances.get(&key) else {
                        continue;
                    };
                    if entry.count == 0 {
                        continue;
                    }
                    let Some(buffer) = entry.buffer.as_ref() else {
                        continue;
                    };
                    let Some(draw_bind_group) = resources.draw_bind_group() else {
                        continue;
                    };
                    let shape = match entry.draw {
                        EmitterDraw::Billboard => PipelineShape::Billboard,
                        EmitterDraw::Trail | EmitterDraw::Mesh(_) => PipelineShape::Geometry,
                    };
                    let geometry = match shape {
                        PipelineShape::Billboard => None,
                        PipelineShape::Geometry => match entry.geometry.as_ref() {
                            Some(geometry) if geometry.index_count > 0 => Some(geometry),
                            _ => continue,
                        },
                    };
                    if bound != Some((shape, entry.blend)) {
                        pass.set_pipeline(resources.pipeline(shape, entry.blend));
                        bound = Some((shape, entry.blend));
                    }
                    pass.set_bind_group(0, view_bind_group, &[]);
                    // Per emitter, not once per pass: each effect's authored
                    // texture has its own group-1 bind group. Emitters with no
                    // authored texture (or one still loading) get the default
                    // 1x1 white, which the shader multiplies by the instance
                    // color for a plain colored particle.
                    pass.set_bind_group(1, resources.texture_bind_group(entry.texture), &[]);
                    pass.set_bind_group(2, draw_bind_group, &[entry.draw_offset]);
                    match geometry {
                        None => {
                            pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
                            pass.set_index_buffer(
                                resources.quad_index_buffer.slice(..),
                                acacia_gpu::api::IndexFormat::Uint16,
                            );
                            pass.set_vertex_buffer(1, buffer.slice(..));
                            pass.draw_indexed(0..6, 0, 0..entry.count);
                        }
                        // A ribbon's vertices are already world-space, so it
                        // draws one identity instance over the emitter's whole
                        // strip set; a mesh draws one instance per particle.
                        Some(geometry) => {
                            let Some((vertices, indices)) = geometry.buffers.as_ref() else {
                                continue;
                            };
                            let instances = if entry.draw == EmitterDraw::Trail {
                                pass.set_vertex_buffer(
                                    1,
                                    resources.identity_instance_buffer.slice(..),
                                );
                                0..1
                            } else {
                                pass.set_vertex_buffer(1, buffer.slice(..));
                                0..entry.count
                            };
                            pass.set_vertex_buffer(0, vertices.slice(..));
                            pass.set_index_buffer(
                                indices.slice(..),
                                acacia_gpu::api::IndexFormat::Uint32,
                            );
                            pass.draw_indexed(0..geometry.index_count, 0, instances);
                        }
                    }
                }
            });
        });
    }
}

// ---------------------------------------------------------------------------
// System registration helpers (called by VfxRenderPlugin)
// ---------------------------------------------------------------------------

/// Register the lazy-init + per-frame prep systems in `PreRender`. Insertion
/// order matters: resources first, then the authored-texture uploads and the
/// view uniform (both need the resources' layouts), then the instance uploads
/// (need the resources + camera). Exclusive systems run in registration order
/// within a phase, so this ordering holds.
///
/// `PreRender` (not `EarlyUpdate`) is essential: the particle simulation runs
/// in `Update`, and phases execute in order `EarlyUpdate < Update < ... <
/// PreRender < Render`. Preparing in `EarlyUpdate` uploaded the *previous*
/// frame's particle state (a one-frame render latency — particles spawned this
/// frame were invisible for a frame). Preparing in `PreRender` runs after the
/// simulation and before the `Render` phase that executes the billboard pass,
/// so the instance buffers reflect this frame's state. This mirrors the sibling
/// GPU prep (`render_gpu::prepare_gpu_particles_system`) and the sprite
/// renderer (`prepare_sprite_frame_system`), which both prep in `PreRender`.
///
/// The GPU executor runs between the view uniform and the instance prep: it
/// replays the frame's GPU plans and publishes the GPU draws the instance prep
/// merges into the draw order.
pub(crate) fn register_vfx_render_systems(app: &mut App) {
    if app.world.get_resource::<VfxInstancePrepScratch>().is_none() {
        app.add_resource(VfxInstancePrepScratch::default());
    }
    if app.world.get_resource::<VfxParticleTextures>().is_none() {
        app.add_resource(VfxParticleTextures::new());
    }
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_render_resources_system);
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_particle_textures_system);
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_view_uniform_system);
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    crate::render_gpu::register_vfx_gpu_systems(app);
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_instances_system);
}
