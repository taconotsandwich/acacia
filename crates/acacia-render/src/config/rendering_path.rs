//! The rendering path an authored 3D renderer draws with, and the pipeline
//! shaped for it.

use crate::{RenderPipeline, RenderingPath};

use super::PipelineConfig;
use super::validation::is_2d_renderer_config;

/// The feature that lists the lights reaching each cluster of the view.
const LIGHT_CLUSTERS: &str = "acacia::light_clusters";

/// The rendering path `config` names, if it is a 3D renderer that names one.
/// Errors on a value that names no path.
pub fn authored_rendering_path(config: &PipelineConfig) -> Result<Option<RenderingPath>, String> {
    if is_2d_renderer_config(config) {
        return Ok(None);
    }
    config
        .rendering_path
        .map(|value| {
            RenderingPath::from_authored(value).ok_or_else(|| {
                format!("authored renderer rendering_path {value} names no rendering path")
            })
        })
        .transpose()
}

/// Shape `pipeline` for `path`, or for no path, and return one message for
/// each feature that `config` turns on and the path draws without. The
/// pipeline still draws then, without that feature. A pipeline without the
/// light clusters shades every light at every pixel, which is reported too.
pub fn shape_for_rendering_path(
    config: &PipelineConfig,
    path: Option<RenderingPath>,
    pipeline: &mut RenderPipeline,
) -> Vec<String> {
    let turned_off = pipeline.shape_for(path);
    let Some(path) = path else {
        return Vec::new();
    };
    let mut messages: Vec<String> = turned_off
        .into_iter()
        .filter(|id| {
            config
                .features
                .iter()
                .any(|feature| feature.id == *id && feature.enabled)
        })
        .map(|id| {
            format!(
                "render feature \"{id}\" does not draw on the {path:?} rendering path; the \
                 renderer draws without it"
            )
        })
        .collect();
    if !pipeline.has_feature(LIGHT_CLUSTERS) {
        messages.push(format!(
            "the {path:?} rendering path clusters its lights through \"{LIGHT_CLUSTERS}\", \
             which the pipeline does not have; the renderer shades every light at every pixel"
        ));
    }
    messages
}
