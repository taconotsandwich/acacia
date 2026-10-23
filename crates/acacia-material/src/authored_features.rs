//! Constructors for the authored render features `acacia-material` (together with
//! `acacia-post`'s `post3d` passes and the `acacia-render3d` crate) implements.
//!
//! [`register_authored_feature_constructors`] fills the world's
//! [`RenderFeatureConstructorRegistry`] with a constructor for every catalog
//! feature whose `required_package` is `acacia-rendering3d`. It is called from
//! `UnlitPlugin` build -- the base plugin every render3d composition adds -- so an
//! authored pipeline can construct exactly the 3D features this package
//! composition compiles in. The dimension-neutral post effects register
//! themselves from `acacia-post`.

use acacia_post::{
    DepthCopyFeature, DepthOfFieldConfig, DepthOfFieldFeature, MotionBlurConfig, MotionBlurFeature,
    SsaoConfig, SsaoFeature, TemporalAaConfig, TemporalAaFeature, TemporalAaQuality,
};
use acacia_render::config::settings::{
    setting_f32, setting_f32_in_range, setting_u32, setting_u32_at_least,
};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render3d::{indirect_draw_config_from_settings, IndirectDrawFeature};

use crate::{
    DecalFeature, DeferredLightingFeature, GBufferFeature, LightClustersConfig,
    LightClustersFeature, OpaqueUnlitFeature, ShadowFeature, SkyFeature, TransparentFeature,
};

/// Register every `acacia-rendering3d` catalog feature's constructor into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::shadow_csm", |_settings, _context| {
        Ok(Box::new(ShadowFeature))
    });
    registry.register("acacia::light_clusters", |settings, _context| {
        Ok(Box::new(LightClustersFeature::with_config(
            LightClustersConfig {
                tile_size: setting_u32_at_least(settings, "tile_size", 16, 1)?,
                cluster_count_z: setting_u32_at_least(settings, "cluster_count_z", 24, 1)?,
                max_lights_per_cluster: setting_u32_at_least(
                    settings,
                    "max_lights_per_cluster",
                    64,
                    1,
                )?,
            },
        )))
    });
    registry.register("acacia::opaque_unlit", |_settings, _context| {
        Ok(Box::new(OpaqueUnlitFeature))
    });
    registry.register("acacia::transparent", |_settings, _context| {
        Ok(Box::new(TransparentFeature))
    });
    registry.register("acacia::gbuffer", |_settings, _context| {
        Ok(Box::new(GBufferFeature))
    });
    registry.register("acacia::depth_copy", |_settings, _context| {
        Ok(Box::new(DepthCopyFeature))
    });
    registry.register("acacia::decals", |_settings, _context| {
        Ok(Box::new(DecalFeature::new()))
    });
    registry.register("acacia::ssao", |settings, _context| {
        Ok(Box::new(SsaoFeature::with_config(SsaoConfig {
            radius: setting_f32(settings, "radius", SsaoConfig::default().radius)?,
            bias: setting_f32(settings, "bias", SsaoConfig::default().bias)?,
            sample_count: setting_u32(
                settings,
                "sample_count",
                SsaoConfig::default().sample_count,
            )?,
            enabled: true,
            history_weight: setting_f32(
                settings,
                "history_weight",
                SsaoConfig::default().history_weight,
            )?,
        })))
    });
    registry.register("acacia::contact_shadows", |settings, _context| {
        Ok(Box::new(crate::ContactShadowFeature::with_config(
            crate::ContactShadowConfig::from_settings(settings)?,
        )))
    });
    registry.register("acacia::deferred_lighting", |_settings, _context| {
        Ok(Box::new(DeferredLightingFeature))
    });
    registry.register("acacia::volumetric", |settings, _context| {
        for key in settings.keys() {
            if !["grid_width", "grid_height", "depth_slices"].contains(&key.as_str()) {
                return Err(format!("unknown volumetric quality setting {key}"));
            }
        }
        use acacia_render::config::settings::setting_u32_in_range;
        Ok(Box::new(acacia_post::VolumetricFeature::with_config(
            acacia_post::VolumetricConfig {
                grid_size: glam::UVec3::new(
                    setting_u32_in_range(settings, "grid_width", 160, 1, 256)?,
                    setting_u32_in_range(settings, "grid_height", 90, 1, 256)?,
                    setting_u32_in_range(settings, "depth_slices", 64, 1, 256)?,
                ),
                enabled: true,
            },
        )))
    });
    registry.register("acacia::sky", |settings, _context| {
        Ok(Box::new(SkyFeature::from_settings(settings)?))
    });
    registry.register("acacia::indirect_draw", |settings, _context| {
        Ok(Box::new(IndirectDrawFeature::with_config(
            indirect_draw_config_from_settings(settings)?,
        )))
    });
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
