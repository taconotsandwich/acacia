//! Constructors for the authored UI overlay features `acacia-ui-paint`
//! implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-ui`. It is hosted here (rather than
//! in `acacia-ui`) because this crate owns the concrete overlay feature types;
//! `acacia-ui` calls it from its shared UI plugin build so both `UiPlugin`
//! variants register the same set.

use acacia_render::config::{RenderFeatureConstructorRegistry, RendererContext};

use crate::{
    UiOverlayFeature, UiScreenCameraFeature, UiScreenCameraTargetFeature, UiWorldSpaceFeature,
};

/// Register every `acacia-ui` catalog feature's constructor into `registry`.
///
/// The overlay draws over the frame in either renderer. Camera and world UI
/// test against the scene depth only a 3D renderer has.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::ui_overlay", |_settings, _context| {
        Ok(Box::new(UiOverlayFeature))
    });
    registry.register(
        "acacia::ui_screen_camera",
        |_settings, context| match context {
            RendererContext::Renderer3D => Ok(Box::new(UiScreenCameraFeature)),
            RendererContext::Renderer2D => {
                Ok(Box::new(UiScreenCameraTargetFeature::new("ldr", false)))
            }
        },
    );
    registry.register("acacia::ui_world_space", |_settings, context| {
        Ok(Box::new(UiWorldSpaceFeature::new(
            "ldr",
            context == RendererContext::Renderer3D,
        )))
    });
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
