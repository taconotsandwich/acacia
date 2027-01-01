use crate::{AcaciaRenderer2DId, AcaciaRenderer3DId, CameraSourceKind, RenderTargetSettings};

use super::{
    AcaciaRendererConfig, DepthRenderTargetFormat, HdrRenderTargetFormat, LdrRenderTargetFormat, RenderConfigError,
    RenderTargetConfig,
};

/// The class every renderer asset extends. No file stores it.
const ABSTRACT_RENDERER_ASSET_TYPE: &str = "AcaciaRendererAsset";

/// The camera kind whose cameras draw with a renderer asset of `asset_type`.
pub(super) fn renderer_asset_kind(asset_type: &str) -> Result<CameraSourceKind, RenderConfigError> {
    match asset_type {
        AcaciaRenderer3DId::ASSET_TYPE => Ok(CameraSourceKind::Camera3D),
        AcaciaRenderer2DId::ASSET_TYPE => Ok(CameraSourceKind::Camera2D),
        ABSTRACT_RENDERER_ASSET_TYPE => Err(RenderConfigError::AbstractRendererAssetType),
        other => Err(RenderConfigError::UnsupportedRendererAssetType {
            asset_type: other.to_owned(),
        }),
    }
}

/// The type of the renderer assets cameras of `kind` draw with.
pub(super) fn renderer_asset_type(kind: CameraSourceKind) -> &'static str {
    match kind {
        CameraSourceKind::Camera3D => AcaciaRenderer3DId::ASSET_TYPE,
        CameraSourceKind::Camera2D => AcaciaRenderer2DId::ASSET_TYPE,
    }
}

pub fn validate_renderer_asset_type(config: &AcaciaRendererConfig) -> Result<(), RenderConfigError> {
    config
        .asset_type
        .as_deref()
        .map_or(Ok(()), |asset_type| renderer_asset_kind(asset_type).map(|_| ()))
}

#[must_use]
pub fn is_2d_renderer_config(config: &AcaciaRendererConfig) -> bool {
    config.asset_type.as_deref() == Some(AcaciaRenderer2DId::ASSET_TYPE)
}

/// The camera kind whose cameras draw with a renderer of `config`.
pub(crate) fn renderer_config_kind(config: &AcaciaRendererConfig) -> CameraSourceKind {
    if is_2d_renderer_config(config) {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    }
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
