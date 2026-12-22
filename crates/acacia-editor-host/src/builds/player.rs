//! A player build as editor code sees it: the build preprocessors run
//! before it starts, and the postprocessors after it ends, with its report.

use std::time::Duration;

use acacia_asset::RuntimeRole;
use acacia_editor_protocol::build::{
    BuildConfiguration, BuildProfileId, BuildReport, BuildResultKind, BuildTarget, DirectBuildRequest,
};
use acacia_engine_packages::PlatformBuildTargetSpec;
use serde_json::{Value, json};

/// Who asked for a player build, which decides what the project must enable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerBuildOrigin {
    /// The Build window or `BuildPipeline`: the project must enable
    /// `acacia-platform-build` and the build's target.
    Pipeline,
    /// A build named by its parts, as `acacia build` names one: any target
    /// the CLI knows, with no platform-build package needed.
    Direct,
}

/// One player build: a target and a cargo profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerBuild {
    pub target: &'static PlatformBuildTargetSpec,
    /// `dev` or `release`.
    pub profile: &'static str,
    pub output_path: Option<String>,
    pub startup_node_asset: Option<String>,
    pub aot: Option<bool>,
    /// The client player, or the dedicated server.
    pub role: RuntimeRole,
    /// The machine that builds, when it is not this one.
    pub host: Option<String>,
    pub managed_mode: Option<String>,
    pub size_report: Option<bool>,
    pub size_reference: Option<u64>,
    pub import_cache_retry: Option<String>,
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
            host: None,
            managed_mode: None,
            size_report: None,
            size_reference: None,
            import_cache_retry: None,
            origin: PlayerBuildOrigin::Pipeline,
        }
    }

    /// The build the parts name. A target left out is this machine's.
    pub(crate) fn direct(request: DirectBuildRequest) -> Result<Self, String> {
        let target = request.target.as_deref().unwrap_or(std::env::consts::OS);
        let target = acacia_engine_packages::platform_build_target(target)
            .ok_or_else(|| format!("Unknown build target '{target}'."))?;
        let profile = match request.profile.as_deref() {
            None | Some("dev") => "dev",
            Some("release") => "release",
            Some(other) => return Err(format!("Unknown build profile '{other}'.")),
        };
        Ok(Self {
            target,
            profile,
            output_path: request.output_path,
            startup_node_asset: request.startup_node_asset,
            aot: request.aot,
            role: request.role.unwrap_or_default(),
            host: request.host,
            managed_mode: request.managed_mode,
            size_report: request.size_report,
            size_reference: request.size_reference,
            import_cache_retry: request.import_cache_retry,
            origin: PlayerBuildOrigin::Direct,
        })
    }

    /// The build route's arguments for this build. A build that runs its
    /// player is one of a profile, with no parts of its own.
    pub(super) fn arguments(&self, run: bool) -> Value {
        if run {
            return json!({ "id": self.profile_id(), "options": { "runAfterBuild": true } });
        }
        json!(DirectBuildRequest {
            target: Some(self.target.token.to_owned()),
            profile: Some(self.profile.to_owned()),
            role: Some(self.role),
            output_path: self.output_path.clone(),
            startup_node_asset: self.startup_node_asset.clone(),
            aot: self.aot,
            host: self.host.clone(),
            managed_mode: self.managed_mode.clone(),
            size_report: self.size_report,
            size_reference: self.size_reference,
            import_cache_retry: self.import_cache_retry.clone(),
        })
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

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "target": self.target.token,
            "label": self.target.label,
            "profile": self.profile,
            "role": self.role.as_str(),
            "outputPath": self.output_path.as_deref().unwrap_or_default(),
            "startupNodeAsset": self.startup_node_asset.as_deref().unwrap_or_default(),
            "aot": self.aot,
        })
    }
}

/// How a player build ended.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerBuildReport {
    pub build: PlayerBuild,
    /// The build route's result, whoever asked for the build.
    pub report: BuildReport,
}

impl PlayerBuildReport {
    /// The report of a build whose worker made none.
    pub fn without_worker(
        build: PlayerBuild,
        result: BuildResultKind,
        duration: Duration,
        errors: Vec<String>,
    ) -> Self {
        let report = BuildReport {
            profile: build.profile_id(),
            result,
            output_path: build.output_path.clone().unwrap_or_default(),
            executable_path: None,
            duration,
            warnings: Vec::new(),
            errors,
            stages: Vec::new(),
            bundle_size: None,
        };
        Self { build, report }
    }

    /// The report's fields, tagged with `key: value`.
    pub(crate) fn to_json(&self, key: &str, value: &str) -> Value {
        let duration_ms = u64::try_from(self.report.duration.as_millis()).unwrap_or(u64::MAX);
        let mut json = serde_json::Map::new();
        json.insert(key.into(), value.into());
        json.insert("build".into(), self.build.to_json());
        json.insert("result".into(), self.report.result.as_str().into());
        json.insert("durationMs".into(), duration_ms.into());
        json.insert("errors".into(), self.report.errors.clone().into());
        json.into()
    }
}

/// Which build processors to run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BuildStage<'a> {
    /// `OnPreprocessBuild`, before the build starts.
    Preprocess(&'a PlayerBuild),
    /// `OnPostprocessBuild`, after it ended.
    Postprocess(&'a PlayerBuildReport),
}

impl BuildStage<'_> {
    pub fn to_json(&self) -> String {
        match self {
            Self::Preprocess(build) => json!({ "stage": "preprocess", "build": build.to_json() }),
            Self::Postprocess(report) => report.to_json("stage", "postprocess"),
        }
        .to_string()
    }
}
