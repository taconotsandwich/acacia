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
use acacia_render::FRAME_TARGET_GRAPH_OUTPUT;

use crate::{UiOverlayFeature, UiOverlayTargetFeature, UiScreenCameraFeature, UiWorldSpaceFeature};

/// Register every `acacia-ui` catalog feature's constructor into `registry`.
///
/// `acacia::ui_overlay` is context-sensitive: a standard renderer composites the
/// overlay directly, while a 2D renderer targets the graph output.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::ui_overlay", |_settings, context| match context {
        RendererContext::Standard => Ok(Box::new(UiOverlayFeature)),
        RendererContext::Renderer2D => Ok(Box::new(UiOverlayTargetFeature::new(
            FRAME_TARGET_GRAPH_OUTPUT,
        ))),
    });
    registry.register("acacia::ui_screen_camera", |_settings, _context| {
        Ok(Box::new(UiScreenCameraFeature))
    });
    registry.register("acacia::ui_world_space", |_settings, _context| {
        Ok(Box::new(UiWorldSpaceFeature))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::config::authored_feature_catalog;

    #[test]
    fn registers_exactly_the_ui_catalog_features() {
        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);

        for descriptor in authored_feature_catalog() {
            let expected = descriptor.required_package == "acacia-ui";
            assert_eq!(
                registry.contains(descriptor.feature_id),
                expected,
                "feature {} presence must match its acacia-ui ownership",
                descriptor.feature_id
            );
        }
    }
}
