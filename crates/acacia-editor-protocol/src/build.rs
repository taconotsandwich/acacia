use acacia_asset::RuntimeRole;
use serde::{Deserialize, Serialize};
use std::{fmt, time::Duration};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BuildProfileId(pub String);

impl BuildProfileId {
    /// The id of the profile that builds `target` in `configuration` for
    /// `role`: `<token>-<profile>` for the client and `<token>-<profile>-server`
    /// for the server, so the two roles never share a report or a selector.
    pub fn new(target: BuildTarget, configuration: BuildConfiguration, role: RuntimeRole) -> Self {
        let id = format!("{}-{}", target.token(), configuration.profile());
        Self(if role.is_server() { format!("{id}-server") } else { id })
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

/// The target token, configuration and role `id` names, or `None` when it does
/// not end the way [`BuildProfileId::new`] ends an id.
pub fn build_profile_parts(id: &BuildProfileId) -> Option<(&str, BuildConfiguration, RuntimeRole)> {
    let (id, role) = match id.0.strip_suffix("-server") {
        Some(id) => (id, RuntimeRole::Server),
        None => (id.0.as_str(), RuntimeRole::Client),
    };
    [BuildConfiguration::Debug, BuildConfiguration::Release]
        .into_iter()
        .find_map(|configuration| {
            let token = id.strip_suffix(configuration.profile())?.strip_suffix('-')?;
            Some((token, configuration, role))
        })
}

impl fmt::Display for BuildProfileId {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(output)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildTarget {
    Windows,
    MacOS,
    Linux,
    SteamOS,
    Fedora,
    Ubuntu,
    Web,
    Ios,
    Android,
    IosSimulator,
    Bare,
}

impl BuildTarget {
    pub fn token(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::MacOS => "macos",
            Self::Linux => "linux",
            Self::SteamOS => "steamos",
            Self::Fedora => "fedora",
            Self::Ubuntu => "ubuntu",
            Self::Web => "web",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::IosSimulator => "ios-sim",
            Self::Bare => "bare",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        Some(match token {
            "windows" => Self::Windows,
            "macos" => Self::MacOS,
            "linux" => Self::Linux,
            "steamos" => Self::SteamOS,
            "fedora" => Self::Fedora,
            "ubuntu" => Self::Ubuntu,
            "web" => Self::Web,
            "ios" => Self::Ios,
            "android" => Self::Android,
            "ios-sim" => Self::IosSimulator,
            "bare" => Self::Bare,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildConfiguration {
    Debug,
    Release,
}

impl BuildConfiguration {
    pub fn profile(self) -> &'static str {
        match self {
            Self::Debug => "dev",
            Self::Release => "release",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildResultKind {
    Succeeded,
    Failed,
    Cancelled,
}

impl BuildResultKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildProfile {
    pub id: BuildProfileId,
    pub name: String,
    pub target: BuildTarget,
    pub configuration: BuildConfiguration,
    #[serde(default)]
    pub role: RuntimeRole,
    pub output_path: String,
    pub startup_node_asset: String,
    pub development: bool,
    pub aot: Option<bool>,
}

impl BuildProfile {
    pub fn platform(target: BuildTarget, configuration: BuildConfiguration, role: RuntimeRole, name: String) -> Self {
        Self {
            id: BuildProfileId::new(target, configuration, role),
            name,
            target,
            configuration,
            role,
            output_path: String::new(),
            startup_node_asset: String::new(),
            development: configuration == BuildConfiguration::Debug,
            aot: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildOptions {
    pub clean: bool,
    pub run_after_build: bool,
    pub wait_for_completion: bool,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            clean: false,
            run_after_build: false,
            wait_for_completion: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildStageTiming {
    pub stage: String,
    pub component: String,
    pub action: String,
    #[serde(rename = "durationMs", with = "duration_millis")]
    pub duration: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleSizeGroup {
    pub name: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundleSizeSummary {
    pub root: String,
    pub exe_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_lib_bytes: Option<u64>,
    pub scripts_bytes: u64,
    pub data_bytes: u64,
    #[serde(default)]
    pub groups: Vec<BundleSizeGroup>,
    pub other_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildReport {
    pub profile: BuildProfileId,
    pub result: BuildResultKind,
    pub output_path: String,
    /// The product's executable when the target has one a tool can run: the
    /// desktop bundle's executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable_path: Option<String>,
    #[serde(rename = "durationMs", with = "duration_millis")]
    pub duration: Duration,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    #[serde(default)]
    pub stages: Vec<BuildStageTiming>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_size: Option<BundleSizeSummary>,
}

/// What a lighting bake wrote and what it warned of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingBakeReport {
    pub message: String,
    pub written: Vec<String>,
    pub warnings: Vec<String>,
}

impl From<LightingBakeReport> for serde_json::Value {
    fn from(report: LightingBakeReport) -> Self {
        serde_json::json!({
            "message": report.message,
            "written": report.written,
            "warnings": report.warnings,
        })
    }
}

mod duration_millis {
    use super::*;
    use serde::{Deserializer, Serializer, de::Error};
    pub fn serialize<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(duration.as_secs_f64() * 1000.0)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let milliseconds = f64::deserialize(deserializer)?;
        Duration::try_from_secs_f64(milliseconds / 1000.0).map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildSelection {
    Id(BuildProfileId),
    Profile(BuildProfile),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildRequest {
    pub selection: BuildSelection,
    pub options: BuildOptions,
}

/// A build by its parts. What is left out takes the project's or the
/// machine's default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectBuildRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<RuntimeRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup_node_asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aot: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_report: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_reference: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_cache_retry: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerBuildCall {
    Pipeline(BuildRequest),
    Direct(DirectBuildRequest),
}

impl BuildRequest {
    pub(crate) fn parse(
        arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    ) -> Result<Self, crate::routes::RouteArgumentError> {
        let selection = match (arguments.get("id"), arguments.get("profile")) {
            (Some(crate::EditorHostValue::String(id)), None) if !id.trim().is_empty() => {
                BuildSelection::Id(BuildProfileId(id.clone()))
            }
            (None, Some(profile)) => {
                let value =
                    serde_json::to_value(profile).map_err(crate::routes::RouteArgumentError::InvalidBuildProfile)?;
                BuildSelection::Profile(
                    serde_json::from_value(value).map_err(crate::routes::RouteArgumentError::InvalidBuildProfile)?,
                )
            }
            _ => return Err(crate::routes::RouteArgumentError::InvalidBuildSelection),
        };
        let options = match arguments.get("options") {
            None | Some(crate::EditorHostValue::Null) => BuildOptions::default(),
            Some(options) => {
                let value =
                    serde_json::to_value(options).map_err(crate::routes::RouteArgumentError::InvalidBuildOptions)?;
                serde_json::from_value(value).map_err(crate::routes::RouteArgumentError::InvalidBuildOptions)?
            }
        };
        Ok(Self { selection, options })
    }

    /// The build this asks for, by its parts. A build that runs its player is
    /// one of a profile, with no parts of its own.
    pub fn direct(self) -> Result<DirectBuildRequest, crate::routes::RouteArgumentError> {
        use crate::routes::RouteArgumentError;
        if self.options.clean {
            return Err(RouteArgumentError::CleanBuildUnsupported);
        }
        let build = self.selection.direct()?;
        let overridden = build.output_path.is_some() || build.startup_node_asset.is_some() || build.aot.is_some();
        if self.options.run_after_build && overridden {
            return Err(RouteArgumentError::RunOverridesBuildProfile);
        }
        Ok(build)
    }
}

impl BuildSelection {
    /// The build this selects, by its parts. A profile object may override only
    /// the output path, startup node and AOT choice of its target's platform
    /// profile.
    fn direct(self) -> Result<DirectBuildRequest, crate::routes::RouteArgumentError> {
        use crate::routes::RouteArgumentError;
        let profile = match self {
            Self::Id(id) => {
                let (target, configuration, role) =
                    build_profile_parts(&id).ok_or(RouteArgumentError::InvalidBuildProfileId)?;
                return Ok(DirectBuildRequest {
                    target: Some(target.to_owned()),
                    profile: Some(configuration.profile().to_owned()),
                    role: Some(role),
                    ..DirectBuildRequest::default()
                });
            }
            Self::Profile(profile) => profile,
        };
        let platform = BuildProfile {
            output_path: profile.output_path.clone(),
            startup_node_asset: profile.startup_node_asset.clone(),
            aot: profile.aot,
            ..BuildProfile::platform(
                profile.target,
                profile.configuration,
                profile.role,
                profile.name.clone(),
            )
        };
        if profile != platform {
            return Err(RouteArgumentError::BuildProfileOverride);
        }
        let given = |value: String| (!value.is_empty()).then_some(value);
        Ok(DirectBuildRequest {
            target: Some(profile.target.token().to_owned()),
            profile: Some(profile.configuration.profile().to_owned()),
            role: Some(profile.role),
            output_path: given(profile.output_path),
            startup_node_asset: given(profile.startup_node_asset),
            aot: profile.aot,
            ..DirectBuildRequest::default()
        })
    }
}

impl PlayerBuildCall {
    /// The build the arguments of the build route ask for, once they have the
    /// types the route declares.
    pub fn parse(
        arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    ) -> Result<Self, crate::routes::RouteArgumentError> {
        use crate::{EditorHostValue, routes::RouteArgumentError};
        let pipeline = |name: &str, value: &EditorHostValue| match name {
            "id" | "options" => true,
            _ => name == "profile" && matches!(value, EditorHostValue::Object(_)),
        };
        if arguments.iter().any(|(name, value)| pipeline(name, value)) {
            let direct = |(name, value): (&String, &EditorHostValue)| {
                !pipeline(name, value) && !matches!(value, EditorHostValue::Null)
            };
            if arguments.iter().any(direct) {
                return Err(RouteArgumentError::InvalidBuildSelection);
            }
            return BuildRequest::parse(arguments).map(Self::Pipeline);
        }
        serde_json::to_value(arguments)
            .and_then(serde_json::from_value)
            .map(Self::Direct)
            .map_err(RouteArgumentError::InvalidBuildArguments)
    }
}

#[cfg(test)]
#[path = "tests/build/mod.rs"]
mod tests;
