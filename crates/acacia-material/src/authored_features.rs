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
    DepthCopyFeature, DepthOfFieldConfig, DepthOfFieldFeature, MotionBlurConfig, MotionBlurFeature, SsaoConfig,
    SsaoFeature, TemporalAaConfig, TemporalAaFeature, TemporalAntiAliasingQuality,
};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::config::settings::{setting_f32, setting_f32_in_range, setting_u32, setting_u32_at_least};
use acacia_render3d::{IndirectDrawFeature, indirect_draw_config_from_settings};

use crate::{
    DecalFeature, DeferredLightingFeature, GBufferFeature, LightClustersConfig, LightClustersFeature,
    OpaqueUnlitFeature, ShadowFeature, SkyFeature, TransparentFeature,
};

/// Register every `acacia-rendering3d` catalog feature's constructor into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::shadow_csm", |_settings, _context| Ok(Box::new(ShadowFeature)));
    registry.register("acacia::light_clusters", |settings, _context| {
        let config = (|| {
            Ok::<_, acacia_render::RenderSettingError>(LightClustersConfig {
                tile_size: setting_u32_at_least(settings, "tile_size", 16, 1)?,
                cluster_count_z: setting_u32_at_least(settings, "cluster_count_z", 24, 1)?,
                max_lights_per_cluster: setting_u32_at_least(settings, "max_lights_per_cluster", 64, 1)?,
            })
        })()
        .map_err(|error| error.to_string())?;
        Ok(Box::new(LightClustersFeature::with_config(config)))
    });
    registry.register("acacia::opaque_unlit", |_settings, _context| {
        Ok(Box::new(OpaqueUnlitFeature))
    });
    registry.register("acacia::transparent", |_settings, _context| {
        Ok(Box::new(TransparentFeature))
    });
    registry.register("acacia::gbuffer", |_settings, _context| Ok(Box::new(GBufferFeature)));
    registry.register("acacia::depth_copy", |_settings, _context| {
        Ok(Box::new(DepthCopyFeature))
    });
    registry.register("acacia::decals", |_settings, _context| {
        Ok(Box::new(DecalFeature::new()))
    });
    registry.register("acacia::ssao", |settings, _context| {
        let config = (|| {
            Ok::<_, acacia_render::RenderSettingError>(SsaoConfig {
                radius: setting_f32(settings, "radius", SsaoConfig::default().radius)?,
                bias: setting_f32(settings, "bias", SsaoConfig::default().bias)?,
                sample_count: setting_u32(settings, "sample_count", SsaoConfig::default().sample_count)?,
                enabled: true,
                history_weight: setting_f32(settings, "history_weight", SsaoConfig::default().history_weight)?,
            })
        })()
        .map_err(|error| error.to_string())?;
        Ok(Box::new(SsaoFeature::with_config(config)))
    });
    registry.register("acacia::contact_shadows", |settings, _context| {
        Ok(Box::new(crate::ContactShadowFeature::with_config(
            crate::ContactShadowConfig::from_settings(settings)?,
        )))
    });
    registry.register("acacia::deferred_lighting", |_settings, _context| {
        Ok(Box::new(DeferredLightingFeature))
    });
    registry.register("acacia::subsurface", |_settings, _context| {
        Ok(Box::new(crate::SubsurfaceFeature::new()))
    });
    registry.register("acacia::depth_of_field", |settings, _context| {
        Ok(Box::new(DepthOfFieldFeature::with_config(DepthOfFieldConfig {
            max_blur_radius: setting_f32_in_range(
                settings,
                "max_blur_radius",
                DepthOfFieldConfig::default().max_blur_radius,
                0.0,
                0.1,
            )
            .map_err(|error| error.to_string())?,
        })))
    });
    registry.register("acacia::motion_blur", |settings, _context| {
        let defaults = MotionBlurConfig::default();
        let sample_count =
            setting_u32(settings, "sample_count", defaults.sample_count).map_err(|error| error.to_string())?;
        if !(4..=64).contains(&sample_count) {
            return Err("setting \"sample_count\" must be between 4 and 64".to_owned());
        }
        let config = (|| {
            Ok::<_, acacia_render::RenderSettingError>(MotionBlurConfig {
                amount: setting_f32_in_range(settings, "amount", defaults.amount, 0.0, 1.0)?,
                max_blur_radius: setting_f32_in_range(settings, "max_blur_radius", defaults.max_blur_radius, 0.0, 0.1)?,
                sample_count,
            })
        })()
        .map_err(|error| error.to_string())?;
        Ok(Box::new(MotionBlurFeature::with_config(config)))
    });
    registry.register("acacia::temporal_aa", |settings, _context| {
        let defaults = TemporalAaConfig::default();
        let quality = setting_u32(settings, "quality", defaults.quality.index()).map_err(|error| error.to_string())?;
        let quality = TemporalAntiAliasingQuality::from_index(quality)
            .ok_or_else(|| format!("setting \"quality\" must be 0 (Low), 1 (Medium) or 2 (High); got {quality}"))?;
        let config = (|| {
            Ok::<_, acacia_render::RenderSettingError>(TemporalAaConfig {
                quality,
                sharpness: setting_f32_in_range(settings, "sharpness", defaults.sharpness, 0.0, 1.0)?,
                current_frame_weight: setting_f32_in_range(
                    settings,
                    "current_frame_weight",
                    defaults.current_frame_weight,
                    0.01,
                    1.0,
                )?,
                anti_flicker: setting_f32_in_range(settings, "anti_flicker", defaults.anti_flicker, 0.0, 1.0)?,
            })
        })()
        .map_err(|error| error.to_string())?;
        Ok(Box::new(TemporalAaFeature::with_config(config)))
    });
    registry.register("acacia::volumetric", |settings, _context| {
        for key in settings.keys() {
            if !["grid_width", "grid_height", "depth_slices"].contains(&key.as_str()) {
                return Err(format!("unknown volumetric quality setting {key}"));
            }
        }
        use acacia_render::config::settings::setting_u32_in_range;
        let grid_size = (|| {
            Ok::<_, acacia_render::RenderSettingError>(glam::UVec3::new(
                setting_u32_in_range(settings, "grid_width", 160, 1, 256)?,
                setting_u32_in_range(settings, "grid_height", 90, 1, 256)?,
                setting_u32_in_range(settings, "depth_slices", 64, 1, 256)?,
            ))
        })()
        .map_err(|error| error.to_string())?;
        Ok(Box::new(acacia_post::VolumetricFeature::with_config(
            acacia_post::VolumetricConfig {
                grid_size,
                enabled: true,
            },
        )))
    });
    registry.register("acacia::sky", |settings, _context| {
        Ok(Box::new(
            SkyFeature::from_settings(settings).map_err(|error| error.to_string())?,
        ))
    });
    registry.register("acacia::indirect_draw", |settings, _context| {
        Ok(Box::new(IndirectDrawFeature::with_config(
            indirect_draw_config_from_settings(settings).map_err(|error| error.to_string())?,
        )))
    });
}

#[cfg(test)]
#[path = "tests/authored_features/mod.rs"]
mod tests;
