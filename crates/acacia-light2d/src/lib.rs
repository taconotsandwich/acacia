//! Optional 2D lighting for Acacia games.
//!
//! Phase 1 — components, node descriptors, and plugin scaffold.
//! Phase 2 — GPU light buffer, per-frame upload, and fullscreen render pass.
//! Phase 3 — sprite normal-map MRT; directional lights sample per-pixel normals.
//! Phase 4 — point light CPU culling (via [`Light2DViewport`]) and per-pixel
//!            point-light shading with distance attenuation and falloff.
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
pub use shadowcaster2d_serde::register_shadowcaster2d_descriptor;

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;
use acacia_render::RenderPipeline;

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

        // Per-frame light upload system.
        frame_prep::register_frame_prep_system(app);

        // Render feature registration (no-op when RenderPipeline is absent, e.g.
        // headless builds). Mirrors SpriteRenderPlugin at
        // `crates/acacia-sprite/src/render_plugin.rs:24-31`.
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(Light2DRenderFeature::default()));
        }
    }
}
