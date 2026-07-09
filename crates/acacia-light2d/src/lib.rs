//! Optional 2D lighting for Acacia games.
//!
//! Phase 1 — components, node descriptors, and plugin scaffold.
//! Phase 2 — GPU light buffer, per-frame upload, and fullscreen render pass.
//! Phase 3 — sprite normal-map MRT; directional lights sample per-pixel normals.
//! Phase 4 — point light CPU culling (via [`Light2DViewport`]) and per-pixel
//!            point-light shading with distance attenuation and falloff.
//! Phase 5 — shadow casting from `ShadowCaster2D` polygons via a 1D-per-light
//!            shadow map generated in a compute pass.
//!
//! Components:
//! - [`PointLight2D`] — point emitter with radius and falloff.
//! - [`DirectionalLight2D`] — infinite parallel light.
//! - [`AmbientLight2D`] — constant background light (per-entity component).
//! - [`ShadowCaster2D`] — closed polygon occluder in local space.
//! - [`Light2DActive`] — marker resource signalling to the sprite renderer that
//!   the light2d pass is installed (used in Phase 3 to enable normal-map MRT).
//! - [`Light2DViewport`] — per-frame camera viewport data written by the sprite
//!   layer; used for point-light CPU culling and GPU world-pos reconstruction.
//!
//! `Light2DPlugin` is intentionally NOT included in `Plugins2D`. Games that
//! want 2D lighting must add it explicitly.

mod ambientlight2d_serde;
mod components;
mod directionallight2d_serde;
pub mod frame_prep;
pub mod light_buffer;
mod pointlight2d_serde;
pub mod render_feature;
mod serde_helpers;
pub mod shadow;
pub mod shadow_pass;
mod shadowcaster2d_serde;

pub use ambientlight2d_serde::register_ambientlight2d_descriptor;
pub use components::{
    AmbientLight2D, DirectionalLight2D, Light2DActive, Light2DViewport, PointLight2D,
    ShadowCaster2D,
};
pub use directionallight2d_serde::register_directionallight2d_descriptor;
pub use light_buffer::{GpuLight2D, Light2DBuffer, MAX_LIGHTS_2D};
pub use pointlight2d_serde::register_pointlight2d_descriptor;
pub use render_feature::Light2DRenderFeature;
pub use shadow::ShadowPreparedFrame;
pub use shadow_pass::{Shadow2DRenderFeature, ShadowMap2D, SHADOW_MAP_2D_NAME};
pub use shadowcaster2d_serde::register_shadowcaster2d_descriptor;

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;
use acacia_render::{RenderPipeline, FRAME_TARGET_GRAPH_OUTPUT};

/// Registers 2D light components, node serialization descriptors, the GPU
/// light buffer, the per-frame prepare system, and the render feature.
///
/// Inserts [`Light2DActive`] into the world so downstream systems (the sprite
/// render feature in Phase 3) can detect that the lighting pass is active.
///
/// Mirror of [`acacia_light::LightPlugin`] for the 2D subsystem.
pub struct Light2DPlugin;

impl Plugin for Light2DPlugin {
    fn build(&self, app: &mut App) {
        // Component registration.
        app.world.register_component::<PointLight2D>("PointLight2D");
        app.world
            .register_component::<DirectionalLight2D>("DirectionalLight2D");
        app.world
            .register_component::<AmbientLight2D>("AmbientLight2D");
        app.world
            .register_component::<ShadowCaster2D>("ShadowCaster2D");

        // Node-file descriptor registration (no-op when NodeComponentRegistry absent).
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_pointlight2d_descriptor(registry);
            register_directionallight2d_descriptor(registry);
            register_ambientlight2d_descriptor(registry);
            register_shadowcaster2d_descriptor(registry);
        }

        // Marker resource so the sprite render feature can detect lighting is active.
        if app.world.get_resource::<Light2DActive>().is_none() {
            app.add_resource(Light2DActive);
        }

        // CPU-side shadow-prep result.
        if app.world.get_resource::<ShadowPreparedFrame>().is_none() {
            app.add_resource(ShadowPreparedFrame::default());
        }

        // Per-frame systems. Shadow prep runs first so `prepare_lights_2d`
        // can encode each light's slot index into `GpuLight2D.spot_angles[1]`.
        shadow::register_shadow_prep_system(app);
        frame_prep::register_frame_prep_system(app);

        // GPU resources (`Light2DBuffer`, `ShadowMap2D`). Created only when a
        // live `GpuDevice` + `BufferStore` + `BindGroupStore` are present;
        // skipped in headless tests. Pattern from `UnlitPlugin::try_init_gpu`
        // at `crates/acacia-material/src/plugin.rs:117-201`.
        try_init_gpu(app);

        // Render feature registration (no-op when RenderPipeline is absent, e.g.
        // headless builds). Mirrors SpriteRenderPlugin at
        // `crates/acacia-render2d/src/render_plugin.rs:24-31`. The shadow pass
        // must register before the light pass so the graph topology orders
        // shadow2d -> light2d when light2d reads `shadow_map_2d`.
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            let output_target = light2d_output_target(pipeline);
            pipeline.add_feature(Box::new(Shadow2DRenderFeature::default()));
            pipeline.add_feature(Box::new(Light2DRenderFeature::with_target(output_target)));
        }
    }
}

fn light2d_output_target(pipeline: &RenderPipeline) -> &'static str {
    if pipeline.has_feature("acacia::composite") || pipeline.has_feature("acacia::tonemap") {
        "ldr"
    } else {
        FRAME_TARGET_GRAPH_OUTPUT
    }
}

/// Create GPU pipeline resources for the light2d stack when a `GpuDevice` is
/// available. When no `GpuDevice` is present (headless tests) this is a no-op
/// and the render features warn-and-return at execute time.
///
/// Inserts:
/// - `Light2DBuffer` — the per-frame light storage buffer + bind group.
/// - `ShadowMap2D` — the three shadow-pass storage buffers (edges, ranges,
///   per-light position+radius rows).
fn try_init_gpu(app: &mut App) {
    use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice};

    let world = &mut app.world;

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
    {
        return;
    }

    // Remove temporarily to avoid borrow conflicts during construction.
    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();

    if world.get_resource::<Light2DBuffer>().is_none() {
        let light_buffer = Light2DBuffer::new(&gpu, &mut buffers, &mut bind_groups);
        world.insert_resource(light_buffer);
    }
    if world.get_resource::<ShadowMap2D>().is_none() {
        let shadow_map = ShadowMap2D::new(&gpu, &mut buffers);
        world.insert_resource(shadow_map);
    }

    world.insert_resource(gpu);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
}
