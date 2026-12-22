#[cfg(feature = "plugin")]
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};

#[cfg(feature = "plugin")]
use acacia_asset::RuntimeRole;

use crate::{EditorContext, EditorContextError};
pub use acacia_editor_protocol::build::{
    BuildConfiguration, BuildOptions, BuildProfile, BuildProfileId, BuildReport, BuildResultKind, BuildTarget,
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
    #[error("Unknown build target '{target}'")]
    UnknownTarget { target: String },
    #[error("Unknown build profile '{profile}'")]
    UnknownProfile { profile: String },
    #[error("Unknown build result '{result}'")]
    UnknownResult { result: String },
    #[error("{0}")]
    Processor(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// A player build as the native editor sends it.
#[cfg(feature = "plugin")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeBuild {
    target: String,
    profile: String,
    label: String,
    #[serde(default)]
    role: RuntimeRole,
    output_path: String,
    startup_node_asset: String,
    aot: Option<bool>,
}

#[cfg(feature = "plugin")]
impl NativeBuild {
    fn profile(self) -> Result<BuildProfile, BuildProcessorError> {
        let target = BuildTarget::from_token(&self.target)
            .ok_or_else(|| BuildProcessorError::UnknownTarget { target: self.target })?;
        let configuration = match self.profile.as_str() {
            "dev" => BuildConfiguration::Debug,
            "release" => BuildConfiguration::Release,
            _ => {
                return Err(BuildProcessorError::UnknownProfile { profile: self.profile });
            }
        };
        Ok(BuildProfile {
            output_path: self.output_path,
            startup_node_asset: self.startup_node_asset,
            aot: self.aot,
            ..BuildProfile::platform(target, configuration, self.role, self.label)
        })
    }
}

#[cfg(feature = "plugin")]
pub fn run_preprocessor<T: BuildProcessor + Default>(arguments: &str) -> Result<String, BuildProcessorError> {
    #[derive(Deserialize)]
    struct Request {
        build: NativeBuild,
    }
    let request: Request = serde_json::from_str(arguments).map_err(BuildProcessorError::DecodeRequest)?;
    T::default()
        .on_preprocess_build(&request.build.profile()?)
        .map_err(BuildProcessorError::Processor)?;
    Ok(String::new())
}

#[cfg(feature = "plugin")]
pub fn run_postprocessor<T: BuildProcessor + Default>(arguments: &str) -> Result<String, BuildProcessorError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Request {
        build: NativeBuild,
        result: String,
        duration_ms: u64,
        errors: Vec<String>,
    }
    let request: Request = serde_json::from_str(arguments).map_err(BuildProcessorError::DecodeRequest)?;
    let result = BuildResultKind::from_wire(&request.result)
        .ok_or_else(|| BuildProcessorError::UnknownResult { result: request.result })?;
    let profile = request.build.profile()?;
    let report = BuildReport {
        profile: profile.id,
        result,
        output_path: profile.output_path,
        executable_path: None,
        duration: std::time::Duration::from_millis(request.duration_ms),
        warnings: Vec::new(),
        errors: request.errors,
        stages: Vec::new(),
        bundle_size: None,
    };
    T::default()
        .on_postprocess_build(&report)
        .map_err(BuildProcessorError::Processor)?;
    Ok(String::new())
}
