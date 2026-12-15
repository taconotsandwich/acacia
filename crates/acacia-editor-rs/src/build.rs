#[cfg(feature = "plugin")]
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::EditorContext;
pub use acacia_editor_protocol::build::{
    BuildConfiguration, BuildOptions, BuildProfile, BuildProfileId, BuildReport, BuildResultKind, BuildTarget,
};
use acacia_editor_protocol::routes::api;

pub trait BuildProcessor {
    fn on_preprocess_build(
        &mut self,
        _profile: &BuildProfile,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn on_postprocess_build(
        &mut self,
        _report: &BuildReport,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

pub struct BuildPipeline;

fn invoke<T: DeserializeOwned>(route: &str, arguments: Value) -> Result<T, String> {
    serde_json::from_value(EditorContext::current()?.invoke(route, arguments)?).map_err(|error| error.to_string())
}

impl BuildPipeline {
    pub fn get_profiles() -> Result<Vec<BuildProfile>, String> {
        invoke(api::BUILD_BUILD_PIPELINE_GET_PROFILES, json!({}))
    }
    pub fn get_active_profile() -> Result<BuildProfile, String> {
        invoke(api::BUILD_BUILD_PIPELINE_GET_ACTIVE_PROFILE, json!({}))
    }
    pub fn set_active_profile(id: &BuildProfileId) -> Result<(), String> {
        invoke(api::BUILD_BUILD_PIPELINE_SET_ACTIVE_PROFILE, json!({"id": id}))
    }
    pub fn build(id: &BuildProfileId, options: Option<&BuildOptions>) -> Result<BuildReport, String> {
        invoke(api::BUILD_BUILD_PIPELINE_BUILD, json!({"id": id, "options": options}))
    }
    pub fn build_profile(profile: &BuildProfile, options: Option<&BuildOptions>) -> Result<BuildReport, String> {
        invoke(
            api::BUILD_BUILD_PIPELINE_BUILD,
            json!({"profile": profile, "options": options}),
        )
    }
    pub fn build_and_run(id: &BuildProfileId) -> Result<BuildReport, String> {
        invoke(api::BUILD_BUILD_PIPELINE_BUILD_AND_RUN, json!({"id": id}))
    }
    pub fn clean(id: &BuildProfileId) -> Result<(), String> {
        invoke(api::BUILD_BUILD_PIPELINE_CLEAN, json!({"id": id}))
    }
}

/// A player build as the native editor sends it.
#[cfg(feature = "plugin")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeBuild {
    target: String,
    profile: String,
    label: String,
    output_path: String,
    startup_node_asset: String,
    aot: Option<bool>,
}

#[cfg(feature = "plugin")]
impl NativeBuild {
    fn profile(self) -> Result<BuildProfile, String> {
        let target =
            BuildTarget::from_token(&self.target).ok_or_else(|| format!("Unknown build target '{}'", self.target))?;
        let configuration = match self.profile.as_str() {
            "dev" => BuildConfiguration::Debug,
            "release" => BuildConfiguration::Release,
            _ => return Err(format!("Unknown build profile '{}'", self.profile)),
        };
        Ok(BuildProfile {
            output_path: self.output_path,
            startup_node_asset: self.startup_node_asset,
            aot: self.aot,
            ..BuildProfile::platform(target, configuration, self.label)
        })
    }
}

#[cfg(feature = "plugin")]
pub fn run_preprocessor<T: BuildProcessor + Default>(arguments: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Request {
        build: NativeBuild,
    }
    let request: Request = serde_json::from_str(arguments).map_err(|error| error.to_string())?;
    T::default()
        .on_preprocess_build(&request.build.profile()?)
        .map_err(|error| error.to_string())?;
    Ok(String::new())
}

#[cfg(feature = "plugin")]
pub fn run_postprocessor<T: BuildProcessor + Default>(arguments: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Request {
        build: NativeBuild,
        result: String,
        duration_ms: u64,
        errors: Vec<String>,
    }
    let request: Request = serde_json::from_str(arguments).map_err(|error| error.to_string())?;
    let result = BuildResultKind::from_wire(&request.result)
        .ok_or_else(|| format!("Unknown build result '{}'", request.result))?;
    let profile = request.build.profile()?;
    let report = BuildReport {
        profile: profile.id,
        result,
        output_path: profile.output_path,
        duration: std::time::Duration::from_millis(request.duration_ms),
        warnings: Vec::new(),
        errors: request.errors,
        stages: Vec::new(),
        bundle_size: None,
    };
    T::default()
        .on_postprocess_build(&report)
        .map_err(|error| error.to_string())?;
    Ok(String::new())
}
