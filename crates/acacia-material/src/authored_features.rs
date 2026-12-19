//! The authored render features of 3D renderers: the ones `acacia-material`
//! implements, `acacia-post`'s `post3d` passes and `acacia-render3d`'s
//! indirect draws.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with the descriptor and constructor
//! of each. It is called from `UnlitPlugin` build -- the base plugin every
//! render3d composition adds -- so an authored renderer can construct exactly
//! the 3D features this package composition compiles in. The post effects
//! of either camera kind register themselves from `acacia-post`. The
//! features zones blend declare their zone override, which must be the
//! blendable part of the feature's settings.

use acacia_core::SettingSchema;
use acacia_post::{
    AcaciaAntiAliasingFeature, AcaciaDepthCopyFeature, AcaciaDepthOfFieldFeature, AcaciaMotionBlurFeature,
    AcaciaSsaoFeature, AcaciaTemporalAntiAliasingFeature, AcaciaVolumetricFeature, DepthOfFieldOverride,
    MotionBlurOverride,
};
use acacia_render::config::{RenderFeatureConstructorRegistry, RenderFeatureDescriptor};
use acacia_render::{AcaciaRenderFeature, CameraSourceKind};
use acacia_render3d::AcaciaIndirectDrawFeature;
use acacia_zone::ZoneOverride;

use crate::{
    AcaciaContactShadowFeature, AcaciaDecalFeature, AcaciaDeferredLightingFeature, AcaciaGBufferFeature,
    AcaciaLightClustersFeature, AcaciaOpaqueFeature, AcaciaShadowFeature, AcaciaSkyFeature, AcaciaSubsurfaceFeature,
    AcaciaTransparentFeature, ContactShadowOverride,
};

/// Register the descriptor and constructor of every feature a 3D renderer
/// can author that this package composition draws into `registry`, and the
/// settings of a 3D renderer, which are none: describing them marks the
/// composition as drawing `Camera3D` cameras.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    const ONLY_3D: &[CameraSourceKind] = &[CameraSourceKind::Camera3D];
    let blended = "a 3D zone override blends only its feature's blendable settings";
    registry.register_renderer_settings(
        CameraSourceKind::Camera3D,
        SettingSchema::new("AcaciaRenderer3DAsset".to_owned(), Vec::new()).expect("3D renderer settings schema"),
    );
    registry
        .register_feature(|| AcaciaShadowFeature, "AcaciaShadowFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            AcaciaLightClustersFeature::new,
            "AcaciaLightClustersFeatureAsset",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(|| AcaciaOpaqueFeature, "AcaciaOpaqueFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            || AcaciaTransparentFeature,
            "AcaciaTransparentFeatureAsset",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(|| AcaciaGBufferFeature, "AcaciaGBufferFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(|| AcaciaDepthCopyFeature, "AcaciaDepthCopyFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(AcaciaDecalFeature::new, "AcaciaDecalFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(AcaciaSsaoFeature::new, "AcaciaSsaoFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            AcaciaContactShadowFeature::new,
            "AcaciaContactShadowFeatureAsset",
            ONLY_3D,
            Some(&ContactShadowOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            || AcaciaDeferredLightingFeature,
            "AcaciaDeferredLightingFeatureAsset",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaSubsurfaceFeature::new,
            "AcaciaSubsurfaceFeatureAsset",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaDepthOfFieldFeature::new,
            "AcaciaDepthOfFieldFeatureAsset",
            ONLY_3D,
            Some(&DepthOfFieldOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaMotionBlurFeature::new,
            "AcaciaMotionBlurFeatureAsset",
            ONLY_3D,
            Some(&MotionBlurOverride::schema()),
        )
        .expect(blended);
    // The temporal resolve is a 3D renderer's anti-aliasing until it names
    // the screen-space one in its place.
    let temporal = RenderFeatureDescriptor::from_feature(
        &AcaciaTemporalAntiAliasingFeature::new(),
        "AcaciaTemporalAntiAliasingFeatureAsset",
    )
    .with_kinds(ONLY_3D)
    .with_yields_to(AcaciaAntiAliasingFeature::new().id());
    registry.register(temporal, |_kind| Ok(Box::new(AcaciaTemporalAntiAliasingFeature::new())));
    registry
        .register_feature(
            AcaciaVolumetricFeature::new,
            "AcaciaVolumetricFeatureAsset",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(AcaciaSkyFeature::default, "AcaciaSkyFeatureAsset", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            AcaciaIndirectDrawFeature::new,
            "AcaciaIndirectDrawFeatureAsset",
            ONLY_3D,
            None,
        )
        .expect(blended);
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
