use acacia_gpu::TextureFormat;

use crate::RenderTargetSettings;

use super::{PipelineConfig, RenderTargetConfig};

const RENDERER_3D_ASSET_TYPE: &str = "AcaciaRendererAsset3D";
const RENDERER_2D_ASSET_TYPE: &str = "AcaciaRendererAsset2D";
const ABSTRACT_RENDERER_ASSET_TYPE: &str = "AcaciaRendererAsset";

fn short_asset_type(asset_type: &str) -> &str {
    asset_type
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(asset_type)
}

pub fn validate_renderer_asset_type(config: &PipelineConfig) -> Result<(), String> {
    let Some(asset_type) = config.asset_type.as_deref() else {
        return Ok(());
    };
    match short_asset_type(asset_type) {
        RENDERER_3D_ASSET_TYPE | RENDERER_2D_ASSET_TYPE => Ok(()),
        ABSTRACT_RENDERER_ASSET_TYPE => Err(
            "AcaciaRendererAsset is abstract; use AcaciaRendererAsset3D or AcaciaRendererAsset2D"
                .to_string(),
        ),
        other => Err(format!(
            "unsupported renderer asset type \"{other}\"; expected AcaciaRendererAsset3D or AcaciaRendererAsset2D"
        )),
    }
}

#[must_use]
pub fn is_2d_renderer_config(config: &PipelineConfig) -> bool {
    config.asset_type.as_deref().map(short_asset_type) == Some(RENDERER_2D_ASSET_TYPE)
}

pub fn validate_authored_pipeline_order(config: &PipelineConfig) -> Result<(), String> {
    let is_2d_renderer = is_2d_renderer_config(config);

    for (before, after) in [
        ("acacia::gbuffer", "acacia::depth_copy"),
        ("acacia::depth_copy", "acacia::decals"),
        ("acacia::depth_copy", "acacia::ssao"),
        ("acacia::depth_copy", "acacia::contact_shadows"),
        ("acacia::contact_shadows", "acacia::deferred_lighting"),
        ("acacia::contact_shadows", "acacia::opaque_unlit"),
        ("acacia::decals", "acacia::ssao"),
        ("acacia::decals", "acacia::deferred_lighting"),
        ("acacia::ssao", "acacia::deferred_lighting"),
        ("acacia::deferred_lighting", "acacia::subsurface"),
        ("acacia::subsurface", "acacia::opaque_unlit"),
        ("acacia::subsurface", "acacia::volumetric"),
        ("acacia::subsurface", "acacia::sky"),
        ("acacia::subsurface", "acacia::transparent"),
        ("acacia::depth_copy", "acacia::ssr"),
        ("acacia::ssr", "acacia::deferred_lighting"),
        ("acacia::ssr", "acacia::opaque_unlit"),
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
        ("acacia::transparent", "acacia::temporal_aa"),
        ("acacia::ssr", "acacia::temporal_aa"),
        ("acacia::depth_of_field", "acacia::temporal_aa"),
        ("acacia::temporal_aa", "acacia::motion_blur"),
        ("acacia::transparent", "acacia::motion_blur"),
        ("acacia::depth_of_field", "acacia::motion_blur"),
        ("acacia::motion_blur", "acacia::bloom"),
        ("acacia::motion_blur", "acacia::tonemap"),
        ("acacia::temporal_aa", "acacia::bloom"),
        ("acacia::temporal_aa", "acacia::tonemap"),
        ("acacia::shadow_csm", "acacia::opaque_unlit"),
        ("acacia::light_clusters", "acacia::deferred_lighting"),
        ("acacia::light_clusters", "acacia::opaque_unlit"),
        ("acacia::opaque_unlit", "acacia::sky"),
        ("acacia::deferred_lighting", "acacia::volumetric"),
        ("acacia::opaque_unlit", "acacia::volumetric"),
        ("acacia::volumetric", "acacia::sky"),
        ("acacia::volumetric", "acacia::transparent"),
        ("acacia::volumetric", "acacia::tonemap"),
        ("acacia::opaque_unlit", "acacia::tonemap"),
        ("acacia::opaque_unlit", "acacia::world_sprites"),
        ("acacia::world_sprites", "acacia::tonemap"),
        ("acacia::sky", "acacia::tonemap"),
        ("acacia::opaque_unlit", "acacia::transparent"),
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
    config: &PipelineConfig,
    before: &str,
    after: &str,
) -> Result<(), String> {
    let before_index = config
        .features
        .iter()
        .position(|feature| feature.enabled && feature.id == before);
    let after_index = config
        .features
        .iter()
        .position(|feature| feature.enabled && feature.id == after);

    if let (Some(before_index), Some(after_index)) = (before_index, after_index) {
        if before_index > after_index {
            return Err(format!("{before} must be enabled before {after}"));
        }
    }
    Ok(())
}

pub fn render_target_settings_from_config(
    config: &RenderTargetConfig,
) -> Result<RenderTargetSettings, String> {
    let defaults = RenderTargetSettings::default();
    let render_scale = config.render_scale.unwrap_or(defaults.render_scale);
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return Err("render_target.render_scale must be greater than zero".to_string());
    }

    Ok(RenderTargetSettings {
        render_scale,
        hdr_format: match config.hdr_format.as_deref() {
            Some(value) => parse_hdr_format(value)?,
            None => defaults.hdr_format,
        },
        ldr_format: match config.ldr_format.as_deref() {
            Some(value) => parse_ldr_format(value)?,
            None => defaults.ldr_format,
        },
        depth_format: match config.depth_format.as_deref() {
            Some(value) => parse_depth_format(value)?,
            None => defaults.depth_format,
        },
        sample_count: match config.sample_count {
            Some(value @ (1 | 2 | 4 | 8)) => value,
            None => 1,
            Some(value) => {
                return Err(format!(
                    "render_target.sample_count must be 1, 2, 4, or 8, got {value}"
                ));
            }
        },
    })
}

fn parse_hdr_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "rgba16_float" => Ok(TextureFormat::Rgba16Float),
        "rgba32_float" => Ok(TextureFormat::Rgba32Float),
        "rg11b10_ufloat" => Ok(TextureFormat::Rg11b10Ufloat),
        _ => Err(format!("unsupported render_target.hdr_format: \"{value}\"")),
    }
}

fn parse_ldr_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "rgba8_unorm_srgb" => Ok(TextureFormat::Rgba8UnormSrgb),
        "bgra8_unorm_srgb" => Ok(TextureFormat::Bgra8UnormSrgb),
        "rgba8_unorm" => Ok(TextureFormat::Rgba8Unorm),
        "bgra8_unorm" => Ok(TextureFormat::Bgra8Unorm),
        _ => Err(format!("unsupported render_target.ldr_format: \"{value}\"")),
    }
}

fn parse_depth_format(value: &str) -> Result<TextureFormat, String> {
    match value {
        "depth32_float" => Ok(TextureFormat::Depth32Float),
        "depth24_plus" => Ok(TextureFormat::Depth24Plus),
        "depth24_plus_stencil8" => Ok(TextureFormat::Depth24PlusStencil8),
        _ => Err(format!(
            "unsupported render_target.depth_format: \"{value}\""
        )),
    }
}
