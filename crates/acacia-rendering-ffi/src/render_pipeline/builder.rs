use acacia_render::config::{
    add_configured_feature, authored_rendering_path, carry_over_features, is_2d_renderer_config,
    shape_for_rendering_path, validate_authored_pipeline_order, validate_renderer_asset_type,
};
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, AcaciaRendererConfig, CameraSourceKind};

fn is_native_feature(id: &str) -> bool {
    matches!(
        id,
        "acacia::shadow"
            | "acacia::light_clusters"
            | "acacia::opaque"
            | "acacia::transparent"
            | "acacia::gbuffer"
            | "acacia::depth_copy"
            | "acacia::decal"
            | "acacia::ssao"
            | "acacia::contact_shadow"
            | "acacia::deferred_lighting"
            | "acacia::subsurface"
            | "acacia::volumetric"
            | "acacia::sky"
            | "acacia::depth_of_field"
            | "acacia::temporal_anti_aliasing"
            | "acacia::motion_blur"
            | "acacia::bloom"
            | "acacia::color_grading"
            | "acacia::anti_aliasing"
            | "acacia::tonemap"
            | "acacia::sprites"
            | "acacia::world_sprites"
            | "acacia::ui_overlay"
            | "acacia::ui_screen_camera"
            | "acacia::ui_world_space"
            | "acacia::composite"
            | "acacia::indirect_draw"
    )
}

fn is_unsupported_feature(id: &str) -> bool {
    matches!(
        id,
        "acacia::hiz_build" | "acacia::ssr" | "acacia::gpu_cull" | "acacia::skinned_mesh_deform"
    )
}

pub(super) struct BuiltPipeline {
    pub(super) pipeline: AcaciaRenderer,
    /// One message for each feature the config turns on that its rendering
    /// path draws without.
    pub(super) dropped: Vec<String>,
}

/// Build the wholesale-replacement pipeline from a compiled `AcaciaRendererConfig`.
///
/// `build_feature` constructs the concrete `AcaciaRenderFeature` for an authored id;
/// the caller injects a registry-backed closure so a script can only construct
/// features whose package plugin is actually in the composition -- the concrete
/// feature types live downstream of this crate.
///
/// The config vocabulary only covers the built-in features; anything a plugin
/// registered directly in `previous`, the pipeline it replaces (terrain, the
/// depth-normal prepass, ...), would be dropped by the wholesale replace, so
/// those features are carried over. Every feature, built or carried, draws at
/// its event and order.
/// The pipeline is then shaped for the rendering path the config names the
/// way the additive merge shapes it, so a feature the path draws without stays
/// in the pipeline turned off, and each one the config turns on is reported
/// once, and validated as it draws, carried features included.
pub(super) fn build_pipeline_from_config(
    config: &AcaciaRendererConfig,
    previous: Option<AcaciaRenderer>,
    mut build_feature: impl FnMut(
        &str,
        &acacia_binary::Table,
        CameraSourceKind,
    ) -> Result<Box<dyn AcaciaRenderFeature>, String>,
) -> Result<BuiltPipeline, String> {
    let mut pipeline = AcaciaRenderer::new();
    validate_renderer_asset_type(config).map_err(|error| error.to_string())?;
    validate_authored_pipeline_order(config).map_err(|error| error.to_string())?;
    let path = authored_rendering_path(config).map_err(|error| error.to_string())?;
    let builtin_context = if is_2d_renderer_config(config) {
        CameraSourceKind::Camera2D
    } else {
        CameraSourceKind::Camera3D
    };
    for feature_config in &config.features {
        if !is_native_feature(&feature_config.id) {
            if is_unsupported_feature(&feature_config.id) {
                if feature_config.enabled {
                    return Err(format!(
                        "render feature \"{}\" is not supported by the authored render pipeline",
                        feature_config.id
                    ));
                }
                continue;
            }
            return Err(format!("unknown render feature ID: \"{}\"", feature_config.id));
        }

        let feature = build_feature(&feature_config.id, &feature_config.settings, builtin_context)?;
        add_configured_feature(&mut pipeline, feature, feature_config).map_err(|error| error.to_string())?;
    }
    if let Some(previous) = previous {
        carry_over_features(&mut pipeline, previous, |id| !is_native_feature(id));
    }
    let dropped = shape_for_rendering_path(config, path, &mut pipeline)
        .iter()
        .map(ToString::to_string)
        .collect();
    if let Err(errors) = pipeline.validate() {
        let message = errors
            .into_iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!("render pipeline validation failed: {message}"));
    }

    Ok(BuiltPipeline { pipeline, dropped })
}

#[cfg(test)]
#[path = "../tests/render_pipeline/builder.rs"]
mod tests;
