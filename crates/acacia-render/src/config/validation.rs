use crate::{CameraSourceKind, RenderTargetSettings};

use super::{
    AcaciaRendererConfig, DepthRenderTargetFormat, HdrRenderTargetFormat, LdrRenderTargetFormat, RenderConfigError,
    RenderTargetConfig,
};

const RENDERER_3D_ASSET_TYPE: &str = "AcaciaRenderer3DAsset";
const RENDERER_2D_ASSET_TYPE: &str = "AcaciaRenderer2DAsset";
const ABSTRACT_RENDERER_ASSET_TYPE: &str = "AcaciaRendererAsset";

fn short_asset_type(asset_type: &str) -> &str {
    asset_type.rsplit('.').next().unwrap_or(asset_type)
}

pub fn validate_renderer_asset_type(config: &AcaciaRendererConfig) -> Result<(), RenderConfigError> {
    let Some(asset_type) = config.asset_type.as_deref() else {
        return Ok(());
    };
    match short_asset_type(asset_type) {
        RENDERER_3D_ASSET_TYPE | RENDERER_2D_ASSET_TYPE => Ok(()),
        ABSTRACT_RENDERER_ASSET_TYPE => Err(RenderConfigError::AbstractRendererAssetType),
        other => Err(RenderConfigError::UnsupportedRendererAssetType {
            asset_type: other.to_owned(),
        }),
    }
}

#[must_use]
pub fn is_2d_renderer_config(config: &AcaciaRendererConfig) -> bool {
    config.asset_type.as_deref().map(short_asset_type) == Some(RENDERER_2D_ASSET_TYPE)
}

/// The camera kind whose cameras draw with a renderer of `config`.
pub(crate) fn renderer_config_kind(config: &AcaciaRendererConfig) -> CameraSourceKind {
    if is_2d_renderer_config(config) {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    }
}

pub fn validate_authored_pipeline_order(config: &AcaciaRendererConfig) -> Result<(), RenderConfigError> {
    let is_2d_renderer = is_2d_renderer_config(config);

    for (before, after) in [
        ("acacia::gbuffer", "acacia::depth_copy"),
        ("acacia::depth_copy", "acacia::decal"),
        ("acacia::depth_copy", "acacia::ssao"),
        ("acacia::depth_copy", "acacia::contact_shadow"),
        ("acacia::contact_shadow", "acacia::deferred_lighting"),
        ("acacia::contact_shadow", "acacia::opaque"),
        ("acacia::decal", "acacia::ssao"),
        ("acacia::decal", "acacia::deferred_lighting"),
        ("acacia::ssao", "acacia::deferred_lighting"),
        ("acacia::deferred_lighting", "acacia::subsurface"),
        ("acacia::subsurface", "acacia::opaque"),
        ("acacia::subsurface", "acacia::volumetric"),
        ("acacia::subsurface", "acacia::sky"),
        ("acacia::subsurface", "acacia::transparent"),
        ("acacia::depth_copy", "acacia::ssr"),
        ("acacia::ssr", "acacia::deferred_lighting"),
        ("acacia::ssr", "acacia::opaque"),
        ("acacia::ssr", "acacia::ssr_scene_history"),
        ("acacia::world_sprites", "acacia::ssr_scene_history"),
        ("acacia::transparent", "acacia::ssr_scene_history"),
        ("acacia::ssr_scene_history", "acacia::exposure"),
        ("acacia::ssr_scene_history", "acacia::immediate_depth"),
        ("acacia::ssr", "acacia::tonemap"),
        ("acacia::transparent", "acacia::depth_of_field"),
        ("acacia::ssr", "acacia::depth_of_field"),
        ("acacia::depth_of_field", "acacia::bloom"),
        ("acacia::depth_of_field", "acacia::tonemap"),
        // The temporal resolve takes the scene colour every scene pass drew,
        // and hands the post effects its resolved colour.
        ("acacia::transparent", "acacia::temporal_anti_aliasing"),
        ("acacia::ssr", "acacia::temporal_anti_aliasing"),
        ("acacia::depth_of_field", "acacia::temporal_anti_aliasing"),
        ("acacia::temporal_anti_aliasing", "acacia::motion_blur"),
        ("acacia::transparent", "acacia::motion_blur"),
        ("acacia::depth_of_field", "acacia::motion_blur"),
        ("acacia::motion_blur", "acacia::bloom"),
        ("acacia::motion_blur", "acacia::tonemap"),
        ("acacia::temporal_anti_aliasing", "acacia::bloom"),
        ("acacia::temporal_anti_aliasing", "acacia::tonemap"),
        ("acacia::shadow", "acacia::opaque"),
        ("acacia::light_clusters", "acacia::deferred_lighting"),
        ("acacia::light_clusters", "acacia::opaque"),
        ("acacia::opaque", "acacia::sky"),
        ("acacia::deferred_lighting", "acacia::volumetric"),
        ("acacia::opaque", "acacia::volumetric"),
        ("acacia::volumetric", "acacia::sky"),
        ("acacia::volumetric", "acacia::transparent"),
        ("acacia::volumetric", "acacia::tonemap"),
        ("acacia::opaque", "acacia::tonemap"),
        ("acacia::opaque", "acacia::world_sprites"),
        ("acacia::world_sprites", "acacia::tonemap"),
        ("acacia::sky", "acacia::tonemap"),
        ("acacia::opaque", "acacia::transparent"),
        ("acacia::sky", "acacia::transparent"),
        ("acacia::transparent", "acacia::tonemap"),
        ("acacia::sprites", "acacia::ui_world_space"),
        ("acacia::sprites", "acacia::ui_screen_camera"),
        ("acacia::sprites", "acacia::ui_overlay"),
        ("acacia::sprites", "acacia::composite"),
        ("acacia::tonemap", "acacia::ui_screen_camera"),
        ("acacia::ui_screen_camera", "acacia::composite"),
        ("acacia::tonemap", "acacia::composite"),
        ("acacia::tonemap", "acacia::anti_aliasing"),
        // Anti-aliasing resolves "ldr" into "anti_aliased_ldr" and composite
        // prefers that resource, so it must follow every UI pass that writes
        // "ldr". `acacia::ui_overlay` is deliberately absent: in a 2D renderer
        // the overlay paints the swapchain after composite, so requiring it
        // before anti_aliasing would be false there.
        ("acacia::ui_world_space", "acacia::anti_aliasing"),
        ("acacia::ui_screen_camera", "acacia::anti_aliasing"),
        ("acacia::anti_aliasing", "acacia::composite"),
    ] {
        require_feature_before(config, before, after)?;
    }

    if is_2d_renderer {
        require_feature_before(config, "acacia::composite", "acacia::ui_overlay")?;
    } else {
        require_feature_before(config, "acacia::tonemap", "acacia::sprites")?;
        require_feature_before(config, "acacia::tonemap", "acacia::ui_overlay")?;
        require_feature_before(config, "acacia::ui_overlay", "acacia::composite")?;
    }
    Ok(())
}

fn require_feature_before(
    config: &AcaciaRendererConfig,
    before: &'static str,
    after: &'static str,
) -> Result<(), RenderConfigError> {
    let before_index = config
        .features
        .iter()
        .position(|feature| feature.enabled && feature.id == before);
    let after_index = config
        .features
        .iter()
        .position(|feature| feature.enabled && feature.id == after);

    if let (Some(before_index), Some(after_index)) = (before_index, after_index)
        && before_index > after_index
    {
        return Err(RenderConfigError::FeatureOrderViolation { before, after });
    }
    Ok(())
}

pub fn render_target_settings_from_config(
    config: &RenderTargetConfig,
) -> Result<RenderTargetSettings, RenderConfigError> {
    let defaults = RenderTargetSettings::default();
    let render_scale = config.render_scale.unwrap_or(defaults.render_scale);
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return Err(RenderConfigError::InvalidRenderScale);
    }

    Ok(RenderTargetSettings {
        render_scale,
        hdr_format: config
            .hdr_format
            .map_or(defaults.hdr_format, HdrRenderTargetFormat::texture_format),
        ldr_format: config
            .ldr_format
            .map_or(defaults.ldr_format, LdrRenderTargetFormat::texture_format),
        depth_format: config
            .depth_format
            .map_or(defaults.depth_format, DepthRenderTargetFormat::texture_format),
        sample_count: match config.sample_count {
            Some(value @ (1 | 2 | 4 | 8)) => value,
            None => 1,
            Some(sample_count) => {
                return Err(RenderConfigError::InvalidSampleCount { sample_count });
            }
        },
    })
}
