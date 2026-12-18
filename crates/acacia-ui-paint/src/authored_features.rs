//! Constructors for the authored UI overlay features `acacia-ui-paint`
//! implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-ui`. It is hosted here (rather than
//! in `acacia-ui`) because this crate owns the concrete overlay feature types;
//! `acacia-ui` calls it from its shared UI plugin build so both `UIPlugin`
//! variants register the same set.

use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT};

use crate::{
    AcaciaUIOverlayFeature, AcaciaUIOverlayTargetFeature, AcaciaUIScreenCameraFeature,
    AcaciaUIScreenCameraTargetFeature, AcaciaUIWorldSpaceFeature,
};

/// Register every `acacia-ui` catalog feature's constructor into `registry`.
///
/// `acacia::ui_overlay` is context-sensitive: a 3D renderer composites the
/// overlay directly, while a 2D renderer targets the graph output. Camera and
/// world UI test against the scene depth only a 3D renderer has.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::ui_overlay", |_settings, context| match context {
        CameraSourceKind::Camera3D => Ok(Box::new(AcaciaUIOverlayFeature)),
        CameraSourceKind::Camera2D => Ok(Box::new(AcaciaUIOverlayTargetFeature::new(FRAME_TARGET_GRAPH_OUTPUT))),
        kind => Err(unsupported_kind("acacia::ui_overlay", kind)),
    });
    registry.register("acacia::ui_screen_camera", |_settings, context| match context {
        CameraSourceKind::Camera3D => Ok(Box::new(AcaciaUIScreenCameraFeature)),
        CameraSourceKind::Camera2D => Ok(Box::new(AcaciaUIScreenCameraTargetFeature::new("ldr", false))),
        kind => Err(unsupported_kind("acacia::ui_screen_camera", kind)),
    });
    registry.register("acacia::ui_world_space", |_settings, context| {
        Ok(Box::new(AcaciaUIWorldSpaceFeature::new(
            "ldr",
            context == CameraSourceKind::Camera3D,
        )))
    });
}

fn unsupported_kind(feature: &str, kind: CameraSourceKind) -> Box<dyn std::error::Error + Send + Sync> {
    format!("render feature \"{feature}\" has no constructor for the {kind:?} camera kind").into()
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
