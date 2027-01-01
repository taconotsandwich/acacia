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
        SettingSchema::new("acacia.render.renderer3d".to_owned(), Vec::new()).expect("3D renderer settings schema"),
    );
    registry
        .register_feature(|| AcaciaShadowFeature, "acacia.render3d.shadowfeature", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            AcaciaLightClustersFeature::new,
            "acacia.render3d.lightclustersfeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(|| AcaciaOpaqueFeature, "acacia.render3d.opaquefeature", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            || AcaciaTransparentFeature,
            "acacia.render3d.transparentfeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(|| AcaciaGBufferFeature, "acacia.render3d.gbufferfeature", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            || AcaciaDepthCopyFeature,
            "acacia.render3d.depthcopyfeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(AcaciaDecalFeature::new, "acacia.render3d.decalfeature", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(AcaciaSsaoFeature::new, "acacia.render3d.ssaofeature", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            AcaciaContactShadowFeature::new,
            "acacia.render3d.contactshadowfeature",
            ONLY_3D,
            Some(&ContactShadowOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            || AcaciaDeferredLightingFeature,
            "acacia.render3d.deferredlightingfeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaSubsurfaceFeature::new,
            "acacia.render3d.subsurfacefeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaDepthOfFieldFeature::new,
            "acacia.render3d.depthoffieldfeature",
            ONLY_3D,
            Some(&DepthOfFieldOverride::schema()),
        )
        .expect(blended);
    registry
        .register_feature(
            AcaciaMotionBlurFeature::new,
            "acacia.render3d.motionblurfeature",
            ONLY_3D,
            Some(&MotionBlurOverride::schema()),
        )
        .expect(blended);
    // The temporal resolve is a 3D renderer's anti-aliasing until it names
    // the screen-space one in its place.
    let temporal = RenderFeatureDescriptor::from_feature(
        &AcaciaTemporalAntiAliasingFeature::new(),
        "acacia.render3d.temporalantialiasingfeature",
    )
    .with_kinds(ONLY_3D)
    .with_yields_to(AcaciaAntiAliasingFeature::new().id());
    registry.register(temporal, |_kind| Ok(Box::new(AcaciaTemporalAntiAliasingFeature::new())));
    registry
        .register_feature(
            AcaciaVolumetricFeature::new,
            "acacia.render3d.volumetricfeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
    registry
        .register_feature(AcaciaSkyFeature::default, "acacia.render3d.skyfeature", ONLY_3D, None)
        .expect(blended);
    registry
        .register_feature(
            AcaciaIndirectDrawFeature::new,
            "acacia.render3d.indirectdrawfeature",
            ONLY_3D,
            None,
        )
        .expect(blended);
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
