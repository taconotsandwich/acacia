//! The authored post-processing features `acacia-post` implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with the descriptor and constructor
//! of every post effect a renderer of either camera kind can author, so this
//! registrar compiles without the `post3d` gate and a 2D-only composition
//! can construct them. The effects zones blend declare their zone override,
//! which must be the blendable part of the effect's settings.

use acacia_render::CameraSourceKind;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_zone::ZoneOverride;

use crate::zone::{BloomOverride, ColorGradingOverride, TonemapOverride};
use crate::{
    AcaciaAntiAliasingFeature, AcaciaBloomFeature, AcaciaColorGradingFeature, AcaciaCompositeFeature,
    AcaciaTonemapFeature,
};

/// Register the descriptor and constructor of every post effect a renderer
/// of either camera kind can author into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    const BOTH: &[CameraSourceKind] = &[CameraSourceKind::Camera3D, CameraSourceKind::Camera2D];
    let blended = "a post zone override blends only its effect's blendable settings";
    registry
        .register_feature(
            AcaciaBloomFeature::new,
            "acacia.post.bloomfeature",
            BOTH,
            Some(&BloomOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaColorGradingFeature::new,
            "acacia.post.colorgradingfeature",
            BOTH,
            Some(&ColorGradingOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaTonemapFeature::new,
            "acacia.post.tonemapfeature",
            BOTH,
            Some(&TonemapOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaAntiAliasingFeature::new,
            "acacia.post.antialiasingfeature",
            BOTH,
            None,
        )
        .expect(blended);
    registry
        .register_feature(|| AcaciaCompositeFeature, "acacia.post.compositefeature", BOTH, None)
        .expect(blended);
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
