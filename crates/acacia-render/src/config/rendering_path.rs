//! The rendering path an authored 3D renderer draws with, and the pipeline
//! shaped for it.

use crate::{RenderPipeline, RenderingPath};

use super::validation::is_2d_renderer_config;
use super::PipelineConfig;

/// The feature that lights a ForwardPlus pipeline.
const FORWARD_PLUS_LIGHTING: &str = "acacia::forward_plus_lighting";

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
/// pipeline still draws then, without that feature. A ForwardPlus pipeline
/// without the clustered lighting draws as Forward, which is reported too.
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
    if path == RenderingPath::ForwardPlus && !pipeline.has_feature(FORWARD_PLUS_LIGHTING) {
        messages.push(format!(
            "the ForwardPlus rendering path lights through \"{FORWARD_PLUS_LIGHTING}\", which \
             the pipeline does not have; the renderer draws as Forward"
        ));
    }
    messages
}
