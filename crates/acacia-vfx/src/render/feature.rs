use std::collections::HashMap;

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_ecs::world::World;
use acacia_gpu::TextureStore;
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::target_settings::RenderTargetSettings;

use crate::render_gpu::state::GpuParticleState;

use super::gpu_draw::draw_gpu_pool;
use super::output_depth::{VFX_OUTPUT_DEPTH_TARGET, add_vfx_output_depth, prepare_vfx_output_depth_gpu};
use super::prepare::{
    prepare_vfx_instances_system, prepare_vfx_render_resources_system, prepare_vfx_view_uniform_system,
};
use super::registry::VfxViewRegistry;
use super::resources::VfxRenderResources;
use super::scratch::VfxInstancePrepScratch;
use super::targets::{VFX_COLOR_TARGET, VFX_DEPTH_TARGET, billboard_color_format};
use super::textures::{VfxParticleTextures, prepare_vfx_particle_textures_system};
use super::view::VfxViewBuffer;

// ---------------------------------------------------------------------------
// Render feature
// ---------------------------------------------------------------------------

/// The particle render feature. Registered into the active `AcaciaRenderer`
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
pub struct AcaciaVfxBillboardFeature {
    /// Graph resource the `vfx_billboard` pass writes its color attachment into.
    target: std::borrow::Cow<'static, str>,
}

impl Default for AcaciaVfxBillboardFeature {
    fn default() -> Self {
        Self {
            target: VFX_COLOR_TARGET.into(),
        }
    }
}

impl AcaciaVfxBillboardFeature {
    /// Construct the feature writing the default swapchain graph output.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct the feature writing a specific graph color target (e.g.
    /// [`VFX_HDR_COLOR_TARGET`] for a 3D HDR pipeline). Insert a matching
    /// [`VfxBillboardTarget`] so the cached pipeline's color format agrees.
    #[cfg(test)]
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self { target: target.into() }
    }

    fn depth_target(&self) -> &'static str {
        if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            VFX_OUTPUT_DEPTH_TARGET
        } else {
            VFX_DEPTH_TARGET
        }
    }

    /// The graph color target this feature writes.
    pub fn target(&self) -> &str {
        &self.target
    }
}

impl AcaciaRenderFeature for AcaciaVfxBillboardFeature {
    fn id(&self) -> &'static str {
        "acacia::vfx_billboard"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterComposite)
    }

    fn order(&self) -> i32 {
        300
    }

    fn name(&self) -> &str {
        "VFX Billboard Renderer"
    }

    fn description(&self) -> &str {
        "Draws particle emitters (CPU and GPU) with their effects' render modes"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            // Color format follows the configured target so the pass attachment
            // matches the cached pipeline the lazy-init built (keyed off the same
            // target via `VfxBillboardTarget`). Frame output uses matching native
            // depth, while an intermediate target keeps its scene depth and MSAA.
            let color_format = billboard_color_format(world, &self.target);
            let depth_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .depth_format;
            let target = self.target.clone();
            let output_extent = graph.imported_texture(&self.target).and_then(|handle| {
                let textures = world.get_resource::<TextureStore>()?;
                let texture = textures.texture(handle).ok()?;
                Some(acacia_rhi::Extent3d {
                    width: texture.width(),
                    height: texture.height(),
                    depth_or_array_layers: 1,
                })
            });
            let clips_output = self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT;
            let output_upscale = clips_output.then(|| graph.output_upscale());
            let depth_target = self.depth_target();
            if clips_output && let Some(extent) = output_extent {
                add_vfx_output_depth(graph, depth_format, extent);
            }
            let native = graph.native_output_rect();
            let (width, height) = output_extent
                .map(|extent| (extent.width, extent.height))
                .unwrap_or((graph.viewport_width(), graph.viewport_height()));
            let native_rect = acacia_render::CameraViewportPixels {
                x: native.0,
                y: native.1,
                width: native.2,
                height: native.3,
            };
            let output_rects: HashMap<_, _> = world
                .get_resource::<VfxViewRegistry>()
                .map(|registry| {
                    registry
                        .entries
                        .iter()
                        .map(|view| {
                            (
                                view.dimension,
                                (view.descriptor.output_rect)(world, native_rect, width, height),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();

            // GPU particles collide with the scene depth before they draw.
            crate::render_gpu::collision::add_depth_collision_pass(graph, world);

            graph.add_pass("vfx_billboard", move |b| {
                // Composite over whatever earlier features wrote into the color
                // target (LoadOp::Load). If no earlier pass created it (pure-
                // particle pipeline), we create it here.
                b.write_color(&target, color_format);
                // Depth-test (read) when an earlier pass already produced depth;
                // otherwise create it so the pass has a depth attachment that
                // matches the pipeline's depth-stencil state.
                if b.has_resource(depth_target) {
                    b.read_depth(depth_target);
                } else if let Some(extent) = output_extent {
                    b.write_depth_region(depth_target, depth_format, extent);
                } else {
                    b.write_depth(depth_target, depth_format);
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
                    let gpu_state = world.get_resource::<GpuParticleState>();

                    let Some(state) = gpu_state.as_deref() else {
                        return;
                    };
                    let pass = ctx.pass();
                    for &key in &resources.draw_order {
                        if clips_output {
                            let rect = output_rects.get(&key.view.0).copied().flatten();
                            let Some(acacia_render::CameraViewportPixels { x, y, width, height }) = rect else {
                                continue;
                            };
                            pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
                            pass.set_scissor_rect(x, y, width, height);
                        }
                        let Some(view_bind_group) = view.bind_group_for_pass(res.gpu, key.view.0, output_upscale)
                        else {
                            continue;
                        };
                        if let Some(entry) = resources.gpu_draws.get(&key) {
                            draw_gpu_pool(pass, &resources, &view_bind_group, state, key, entry);
                        }
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaVfxBillboardFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(self.target.to_string()),
            PipelineSlot::Depth(self.depth_target().into()),
        ]
    }
}

// ---------------------------------------------------------------------------
// System registration helpers (called by VfxRenderPlugin)
// ---------------------------------------------------------------------------

/// Initialize reusable resources and upload textures in `PreRender`, after
/// particle simulation. The GPU executor runs once there; each output then
/// updates its view and draw lists without advancing simulation.
pub(crate) fn register_vfx_render_systems(app: &mut App) {
    if app.world.get_resource::<VfxInstancePrepScratch>().is_none() {
        app.add_resource(VfxInstancePrepScratch::default());
    }
    if app.world.get_resource::<VfxParticleTextures>().is_none() {
        app.add_resource(VfxParticleTextures::new());
    }
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_render_resources_system);
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_particle_textures_system);
    crate::render_gpu::register_vfx_gpu_systems(app);
    if app
        .world
        .get_resource::<acacia_render::RenderOutputPreparers>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderOutputPreparers::default());
    }
    app.world
        .resource_mut::<acacia_render::RenderOutputPreparers>()
        .register(&["acacia::vfx_billboard"], prepare_vfx_output);
}

fn prepare_vfx_output(world: &mut World) {
    prepare_vfx_output_depth_gpu(world);
    prepare_vfx_render_resources_system(world);
    prepare_vfx_particle_textures_system(world);
    prepare_vfx_view_uniform_system(world);
    let views = world
        .get_resource::<VfxViewRegistry>()
        .map(|registry| registry.entries.clone())
        .unwrap_or_default();
    for view in views {
        (view.descriptor.prepare_draw_order)(world);
    }
    prepare_vfx_instances_system(world);
}
