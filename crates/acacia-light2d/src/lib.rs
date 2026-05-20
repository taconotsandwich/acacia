//! Optional 2D lighting for Acacia games.
//!
//! Phase 1 — components, node descriptors, and plugin scaffold:
//! - [`PointLight2D`] — point emitter with radius and falloff.
//! - [`DirectionalLight2D`] — infinite parallel light.
//! - [`AmbientLight2D`] — constant background light (per-entity component).
//! - [`ShadowCaster2D`] — closed polygon occluder in local space.
//! - [`Light2DActive`] — marker resource signalling to the sprite renderer that
//!   the light2d pass is installed (used in Phase 3 to enable normal-map MRT).
//!
//! `Light2DPlugin` is intentionally NOT included in `Plugins2D`. Games that
//! want 2D lighting must add it explicitly.

mod ambientlight2d_serde;
mod components;
mod directionallight2d_serde;
mod pointlight2d_serde;
mod serde_helpers;
mod shadowcaster2d_serde;

pub use ambientlight2d_serde::register_ambientlight2d_descriptor;
pub use components::{
    AmbientLight2D, DirectionalLight2D, Light2DActive, PointLight2D, ShadowCaster2D,
};
pub use directionallight2d_serde::register_directionallight2d_descriptor;
pub use pointlight2d_serde::register_pointlight2d_descriptor;
pub use shadowcaster2d_serde::register_shadowcaster2d_descriptor;

use acacia_app::{App, Plugin};
use acacia_node::NodeComponentRegistry;

/// Registers 2D light components and their node serialization descriptors.
///
/// Inserts [`Light2DActive`] into the world so downstream systems (the sprite
/// render feature in Phase 3) can detect that the lighting pass is active.
///
/// Mirror of [`acacia_light::LightPlugin`] for the 2D subsystem.
pub struct Light2DPlugin;

impl Plugin for Light2DPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<PointLight2D>("PointLight2D");
        app.world
            .register_component::<DirectionalLight2D>("DirectionalLight2D");
        app.world
            .register_component::<AmbientLight2D>("AmbientLight2D");
        app.world
            .register_component::<ShadowCaster2D>("ShadowCaster2D");

        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_pointlight2d_descriptor(registry);
            register_directionallight2d_descriptor(registry);
            register_ambientlight2d_descriptor(registry);
            register_shadowcaster2d_descriptor(registry);
        }

        if app.world.get_resource::<Light2DActive>().is_none() {
            app.add_resource(Light2DActive);
        }
    }
}
