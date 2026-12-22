//! A player build as editor code sees it: the build preprocessors run
//! before it starts, and the postprocessors after it ends, with its report.

use std::time::Duration;

use acacia_asset::RuntimeRole;
use acacia_editor_protocol::build::{BuildConfiguration, BuildProfileId, BuildReport, BuildResultKind, BuildTarget};
use acacia_engine_packages::PlatformBuildTargetSpec;

/// Who asked for a player build, which decides what the project must enable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerBuildOrigin {
    /// The Build window or `BuildPipeline`: the project must enable
    /// `acacia-platform-build` and the build's target.
    Pipeline,
    /// `Project.Build`, an agent's direct `acacia build`: any target the
    /// CLI knows, with no platform-build package needed.
    Direct,
}

/// One player build: a target and a cargo profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerBuild {
    pub target: &'static PlatformBuildTargetSpec,
    /// `dev` or `release`.
    pub profile: &'static str,
    pub output_path: Option<std::path::PathBuf>,
    pub startup_node_asset: Option<String>,
    pub aot: Option<bool>,
    /// The client player, or the dedicated server.
    pub role: RuntimeRole,
    pub origin: PlayerBuildOrigin,
}

impl PlayerBuild {
    pub fn new(target: &'static PlatformBuildTargetSpec, profile: &'static str) -> Self {
        Self {
            target,
            profile,
            output_path: None,
            startup_node_asset: None,
            aot: None,
            role: RuntimeRole::Client,
            origin: PlayerBuildOrigin::Pipeline,
        }
    }

    /// The id of the build profile this build is of.
    pub(crate) fn profile_id(&self) -> BuildProfileId {
        let target = BuildTarget::from_token(self.target.token).expect("every platform target is a build target");
        let configuration = [BuildConfiguration::Debug, BuildConfiguration::Release]
            .into_iter()
            .find(|configuration| configuration.profile() == self.profile)
            .expect("a player build is dev or release");
        BuildProfileId::new(target, configuration, self.role)
    }

    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "target": self.target.token,
            "label": self.target.label,
            "profile": self.profile,
            "role": self.role.as_str(),
            "outputPath": self.output_path.as_ref().map(|path| path.to_string_lossy()).unwrap_or_default(),
            "startupNodeAsset": self.startup_node_asset.as_deref().unwrap_or_default(),
            "aot": self.aot,
        })
    }
}

/// How a player build ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerBuildReport {
    pub build: PlayerBuild,
    pub result: BuildResultKind,
    pub duration: Duration,
    pub errors: Vec<String>,
}

impl PlayerBuildReport {
    /// The report's fields, tagged with `key: value`.
    pub(crate) fn to_json(&self, key: &str, value: &str) -> serde_json::Value {
        let duration_ms = u64::try_from(self.duration.as_millis()).unwrap_or(u64::MAX);
        let mut json = serde_json::Map::new();
        json.insert(key.into(), value.into());
        json.insert("build".into(), self.build.to_json());
        json.insert("result".into(), self.result.as_str().into());
        json.insert("durationMs".into(), duration_ms.into());
        json.insert("errors".into(), self.errors.clone().into());
        json.into()
    }
}

/// The result of the build route, whoever asked for the build.
impl From<PlayerBuildReport> for BuildReport {
    fn from(report: PlayerBuildReport) -> Self {
        let output_path = report.build.output_path.as_ref();
        Self {
            profile: report.build.profile_id(),
            result: report.result,
            output_path: output_path.map_or_else(String::new, |path| path.to_string_lossy().into_owned()),
            executable_path: None,
            duration: report.duration,
            warnings: Vec::new(),
            errors: report.errors,
            stages: Vec::new(),
            bundle_size: None,
        }
    }
}

/// Which build processors to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildStage<'a> {
    /// `OnPreprocessBuild`, before the build starts.
    Preprocess(&'a PlayerBuild),
    /// `OnPostprocessBuild`, after it ended.
    Postprocess(&'a PlayerBuildReport),
}

impl BuildStage<'_> {
    pub fn to_json(&self) -> String {
        match self {
            Self::Preprocess(build) => {
                serde_json::json!({ "stage": "preprocess", "build": build.to_json() })
            }
            Self::Postprocess(report) => report.to_json("stage", "postprocess"),
        }
        .to_string()
    }
}
