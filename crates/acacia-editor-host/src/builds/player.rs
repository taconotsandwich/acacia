//! A player build as editor code sees it: the build preprocessors run
//! before it starts, and the postprocessors after it ends, with its report.

use std::time::Duration;

use acacia_engine_packages::PlatformBuildTargetSpec;

/// Who asked for a player build, which decides what the project must enable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerBuildOrigin {
    /// The Build window or `BuildPipeline`: the project must enable
    /// `acacia-platform-build` and the build's target.
    Pipeline,
    /// `Build.BuildPlayer`, an agent's direct `acacia build`: any target the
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
    /// Build the headless server player (`acacia build --server`).
    pub headless: bool,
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
            headless: false,
            origin: PlayerBuildOrigin::Pipeline,
        }
    }

    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "target": self.target.token,
            "label": self.target.label,
            "profile": self.profile,
            "outputPath": self.output_path.as_ref().map(|path| path.to_string_lossy()).unwrap_or_default(),
            "startupNodeAsset": self.startup_node_asset.as_deref().unwrap_or_default(),
            "aot": self.aot,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerBuildResult {
    Succeeded,
    Failed,
    Cancelled,
}

impl PlayerBuildResult {
    fn name(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// How a player build ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerBuildReport {
    pub build: PlayerBuild,
    pub result: PlayerBuildResult,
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
        json.insert("result".into(), self.result.name().into());
        json.insert("durationMs".into(), duration_ms.into());
        json.insert("errors".into(), self.errors.clone().into());
        json.into()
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
