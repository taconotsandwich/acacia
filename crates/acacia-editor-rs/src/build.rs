#[cfg(feature = "plugin")]
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};

use crate::{EditorContext, EditorContextError};
pub use acacia_editor_protocol::build::{
    BuildConfiguration, BuildOptions, BuildProfile, BuildProfileId, BuildReport, BuildResultKind, BuildStageTiming,
    BuildTarget, BundleSizeGroup, BundleSizeSummary,
};
use acacia_editor_protocol::routes::api;

/// Why a [`BuildPipeline`] call failed.
#[derive(Debug, thiserror::Error)]
pub enum BuildPipelineError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("{0}")]
    DecodeResponse(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl BuildPipelineError {
    fn from_decode_response(error: serde_json::Error) -> Self {
        Self::DecodeResponse(Box::new(error))
    }
}

pub trait BuildProcessor {
    fn on_preprocess_build(&mut self, _profile: &BuildProfile) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_postprocess_build(&mut self, _report: &BuildReport) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

pub struct BuildPipeline;

fn invoke<T: DeserializeOwned>(route: &str, arguments: Value) -> Result<T, BuildPipelineError> {
    serde_json::from_value(EditorContext::current()?.invoke(route, arguments)?)
        .map_err(BuildPipelineError::from_decode_response)
}

impl BuildPipeline {
    pub fn build(id: &BuildProfileId, options: Option<&BuildOptions>) -> Result<BuildReport, BuildPipelineError> {
        invoke(api::PROJECT_BUILD, json!({"id": id, "options": options}))
    }
    pub fn build_profile(
        profile: &BuildProfile,
        options: Option<&BuildOptions>,
    ) -> Result<BuildReport, BuildPipelineError> {
        invoke(api::PROJECT_BUILD, json!({"profile": profile, "options": options}))
    }
    pub fn clean(id: &BuildProfileId) -> Result<(), BuildPipelineError> {
        invoke::<IgnoredAny>(api::PROJECT_CLEAN, json!({"id": id}))?;
        Ok(())
    }
}

/// Why running a Rust [`BuildProcessor`] callback failed.
#[cfg(feature = "plugin")]
#[derive(Debug, thiserror::Error)]
pub enum BuildProcessorError {
    #[error("{0}")]
    DecodeRequest(#[source] serde_json::Error),
    #[error("{0}")]
    Processor(#[source] Box<dyn std::error::Error + Send + Sync>),
}

#[cfg(feature = "plugin")]
pub fn run_preprocessor<T: BuildProcessor + Default>(arguments: &str) -> Result<String, BuildProcessorError> {
    #[derive(Deserialize)]
    struct Request {
        build: BuildProfile,
    }
    let request: Request = serde_json::from_str(arguments).map_err(BuildProcessorError::DecodeRequest)?;
    T::default()
        .on_preprocess_build(&request.build)
        .map_err(BuildProcessorError::Processor)?;
    Ok(String::new())
}

#[cfg(feature = "plugin")]
pub fn run_postprocessor<T: BuildProcessor + Default>(arguments: &str) -> Result<String, BuildProcessorError> {
    #[derive(Deserialize)]
    struct Request {
        report: BuildReport,
    }
    let request: Request = serde_json::from_str(arguments).map_err(BuildProcessorError::DecodeRequest)?;
    T::default()
        .on_postprocess_build(&request.report)
        .map_err(BuildProcessorError::Processor)?;
    Ok(String::new())
}
