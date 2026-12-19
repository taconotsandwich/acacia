use acacia_render::config::{
    RenderFeatureConstructorRegistry, add_configured_feature, authored_rendering_path, carry_over_features,
    shape_for_rendering_path, validate_authored_pipeline_order, validate_renderer_asset_type,
};
use acacia_render::{AcaciaRenderer, AcaciaRendererConfig, CameraSourceKind};

pub(super) struct BuiltPipeline {
    pub(super) pipeline: AcaciaRenderer,
    /// One message for each feature the config turns on that its rendering
    /// path draws without.
    pub(super) dropped: Vec<String>,
}

/// Build the wholesale-replacement pipeline from a compiled `AcaciaRendererConfig`
/// for a renderer of camera kind `kind`.
///
/// `registry` constructs each feature the config names and applies its
/// settings, so a script can only construct features whose package plugin is
/// actually in the composition. A feature no package registered is an error
/// when the config turns it on and left out when it turns it off.
///
/// The config only names registered features; anything a plugin added
/// directly to `previous`, the pipeline it replaces (terrain, the
/// depth-normal prepass, ...), would be dropped by the wholesale replace, so
/// those features are carried over. Every feature, built or carried, draws at
/// its event and order.
/// The pipeline is then shaped for the rendering path the config names the
/// way the additive merge shapes it, so a feature the path draws without stays
/// in the pipeline turned off, and each one the config turns on is reported
/// once, and validated as it draws, carried features included.
pub(super) fn build_pipeline_from_config(
    config: &AcaciaRendererConfig,
    kind: CameraSourceKind,
    previous: Option<AcaciaRenderer>,
    registry: &RenderFeatureConstructorRegistry,
) -> Result<BuiltPipeline, String> {
    let mut pipeline = AcaciaRenderer::new();
    validate_renderer_asset_type(config).map_err(|error| error.to_string())?;
    validate_authored_pipeline_order(config).map_err(|error| error.to_string())?;
    let path = authored_rendering_path(config).map_err(|error| error.to_string())?;
    for feature_config in &config.features {
        if !registry.contains(&feature_config.id) {
            if feature_config.enabled {
                return Err(format!(
                    "render feature \"{}\" is not registered by a package in this composition",
                    feature_config.id
                ));
            }
            continue;
        }
        let feature = registry
            .construct(&feature_config.id, &feature_config.settings, kind)
            .map_err(|error| error.to_string())?;
        add_configured_feature(&mut pipeline, feature, feature_config).map_err(|error| error.to_string())?;
    }
    if let Some(previous) = previous {
        carry_over_features(&mut pipeline, previous, |id| !registry.contains(id));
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
