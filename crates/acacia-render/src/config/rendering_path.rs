//! The rendering path an authored 3D renderer draws with, and the pipeline
//! shaped for it.

use crate::{AcaciaRenderer, RenderingPath};

use super::validation::is_2d_renderer_config;
use super::{AcaciaRendererConfig, RenderConfigError, RenderFeatureDiagnostic};

/// The rendering path `config` names, if it is a 3D renderer that names one.
/// Errors on a value that names no path.
pub fn authored_rendering_path(config: &AcaciaRendererConfig) -> Result<Option<RenderingPath>, RenderConfigError> {
    if is_2d_renderer_config(config) {
        return Ok(None);
    }
    config
        .rendering_path
        .map(|value| {
            crate::engine::rendering_path_from_authored(value).ok_or(RenderConfigError::InvalidRenderingPath { value })
        })
        .transpose()
}

/// Shape `pipeline` for `path`, or for no path, and return a diagnostic for
/// each feature that `config` turns on and the path draws without. The
/// pipeline still draws then, without that feature. A pipeline without any
/// light-clustering feature shades every light at every pixel, which is
/// reported too.
pub fn shape_for_rendering_path(
    config: &AcaciaRendererConfig,
    path: Option<RenderingPath>,
    pipeline: &mut AcaciaRenderer,
) -> Vec<RenderFeatureDiagnostic> {
    let turned_off = pipeline.shape_for(path);
    let Some(path) = path else {
        return Vec::new();
    };
    let mut diagnostics: Vec<RenderFeatureDiagnostic> = turned_off
        .into_iter()
        .filter(|id| {
            config
                .features
                .iter()
                .any(|feature| feature.id == *id && feature.enabled)
        })
        .map(|feature| RenderFeatureDiagnostic::NotOnRenderingPath { feature, path })
        .collect();
    if !pipeline.has_light_clusters() {
        diagnostics.push(RenderFeatureDiagnostic::NoLightClusters { path });
    }
    diagnostics
}

#[cfg(test)]
#[path = "../tests/config/rendering_path/mod.rs"]
mod tests;
