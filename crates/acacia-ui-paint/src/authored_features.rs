//! The authored UI features `acacia-ui-paint` implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with the descriptor and constructor
//! of every UI feature a renderer can author. It is hosted here (rather than
//! in `acacia-ui`) because this crate owns the concrete overlay feature types;
//! `acacia-ui` calls it from its shared UI plugin build so both `UIPlugin`
//! variants register the same set.

use acacia_render::config::{RenderFeatureConstructorRegistry, RenderFeatureDescriptor};
use acacia_render::{CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT};

use crate::{
    AcaciaUIOverlayFeature, AcaciaUIOverlayTargetFeature, AcaciaUIScreenCameraFeature,
    AcaciaUIScreenCameraTargetFeature, AcaciaUIWorldSpaceFeature,
};

/// Register every UI feature a renderer of either camera kind can author
/// into `registry`, each described as its 3D form.
///
/// `acacia::ui_overlay` is context-sensitive: a 3D renderer composites the
/// overlay directly, while a 2D renderer targets the graph output. Camera and
/// world UI test against the scene depth only a 3D renderer has.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    let described = |feature: &dyn acacia_render::engine::NativeRenderFeature, asset_type| {
        RenderFeatureDescriptor::from_feature(feature, asset_type)
    };
    let overlay = described(&AcaciaUIOverlayFeature, "acacia.uipaint.uioverlayfeature");
    registry.register(overlay, |context| match context {
        CameraSourceKind::Camera3D => Ok(Box::new(AcaciaUIOverlayFeature)),
        CameraSourceKind::Camera2D => Ok(Box::new(AcaciaUIOverlayTargetFeature::new(FRAME_TARGET_GRAPH_OUTPUT))),
        kind => Err(unsupported_kind("acacia::ui_overlay", kind)),
    });
    let screen_camera = described(&AcaciaUIScreenCameraFeature, "acacia.uipaint.uiscreencamerafeature");
    registry.register(screen_camera, |context| match context {
        CameraSourceKind::Camera3D => Ok(Box::new(AcaciaUIScreenCameraFeature)),
        CameraSourceKind::Camera2D => Ok(Box::new(AcaciaUIScreenCameraTargetFeature::new("ldr", false))),
        kind => Err(unsupported_kind("acacia::ui_screen_camera", kind)),
    });
    let world_space = described(
        &AcaciaUIWorldSpaceFeature::new("ldr", true),
        "acacia.uipaint.uiworldspacefeature",
    );
    registry.register(world_space, |context| {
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
