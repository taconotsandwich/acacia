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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildStageTiming {
    pub stage: String,
    pub component: String,
    pub action: String,
    pub duration_ms: f64,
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
    pub staticlib_bytes: Option<u64>,
    pub scripts_bytes: u64,
    pub data_bytes: u64,
    #[serde(default)]
    pub groups: Vec<BundleSizeGroup>,
    pub other_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectBuildRequest {
    pub target: Option<String>,
    pub profile: Option<String>,
    pub role: Option<String>,
    pub output_path: Option<String>,
    pub startup_node_asset: Option<String>,
    pub aot: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerBuildCall {
    Pipeline(BuildRequest),
    Direct(DirectBuildRequest),
}

/// Refuse the arguments `names` lists, which a route takes on the command line
/// and the editor has no use for.
pub fn refuse_command_line_arguments(
    api: &'static str,
    arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    names: &[&'static str],
) -> Result<(), crate::routes::RouteArgumentError> {
    let given = |name: &str| !matches!(arguments.get(name), None | Some(crate::EditorHostValue::Null));
    match names.iter().copied().find(|name| given(name)) {
        Some(argument) => Err(crate::routes::RouteArgumentError::CommandLineArgument { api, argument }),
        None => Ok(()),
    }
}

impl BuildProfileId {
    /// The one profile the editor's clean removes.
    pub(crate) fn parse_clean(
        api: &'static str,
        arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    ) -> Result<Self, crate::routes::RouteArgumentError> {
        refuse_command_line_arguments(api, arguments, &["role", "target", "profile"])?;
        Self::parse_argument(arguments)
    }

    /// The profile id a route names in its `id` argument.
    fn parse_argument(
        arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    ) -> Result<Self, crate::routes::RouteArgumentError> {
        match arguments.get("id") {
            Some(crate::EditorHostValue::String(id)) if !id.trim().is_empty() => Ok(Self(id.clone())),
            _ => Err(crate::routes::RouteArgumentError::InvalidBuildSelection),
        }
    }
}

impl BuildRequest {
    pub(crate) fn parse(
        arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    ) -> Result<Self, crate::routes::RouteArgumentError> {
        let selection = match (arguments.get("id"), arguments.get("profile")) {
            (Some(_), None) => BuildSelection::Id(BuildProfileId::parse_argument(arguments)?),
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
}

impl PlayerBuildCall {
    pub(crate) fn parse(
        api: &'static str,
        arguments: &std::collections::BTreeMap<String, crate::EditorHostValue>,
    ) -> Result<Self, crate::routes::RouteArgumentError> {
        use crate::{EditorHostValue, routes::RouteArgumentError};
        refuse_command_line_arguments(
            api,
            arguments,
            &["host", "managedMode", "sizeReport", "sizeReference", "importCacheRetry"],
        )?;
        let profile = arguments.get("profile");
        let pipeline_keys = arguments.contains_key("id")
            || arguments.contains_key("options")
            || matches!(profile, Some(EditorHostValue::Object(_)));
        let direct_keys = ["target", "role", "outputPath", "startupNodeAsset", "aot"]
            .into_iter()
            .any(|key| arguments.contains_key(key))
            || matches!(profile, Some(EditorHostValue::String(_)));
        if pipeline_keys && direct_keys {
            return Err(RouteArgumentError::InvalidBuildSelection);
        }
        if pipeline_keys {
            return BuildRequest::parse(arguments).map(Self::Pipeline);
        }
        let profile = match profile {
            None | Some(EditorHostValue::Null) => None,
            Some(EditorHostValue::String(value)) => Some(value.clone()),
            Some(_) => return Err(RouteArgumentError::InvalidBuildSelection),
        };
        let optional_string = |name: &'static str| -> Result<Option<String>, RouteArgumentError> {
            match arguments.get(name) {
                None | Some(EditorHostValue::Null) => Ok(None),
                Some(EditorHostValue::String(value)) => Ok(Some(value.clone())),
                Some(_) => Err(RouteArgumentError::ExpectedStringArgument { argument: name }),
            }
        };
        let aot = match arguments.get("aot") {
            None | Some(EditorHostValue::Null) => None,
            Some(EditorHostValue::Bool(value)) => Some(*value),
            Some(_) => {
                return Err(RouteArgumentError::InvalidArgumentType {
                    api,
                    argument: "aot",
                    expected: "bool",
                });
            }
        };
        Ok(Self::Direct(DirectBuildRequest {
            target: optional_string("target")?,
            profile,
            role: optional_string("role")?,
            output_path: optional_string("outputPath")?,
            startup_node_asset: optional_string("startupNodeAsset")?,
            aot,
        }))
    }
}

#[cfg(test)]
#[path = "tests/build/mod.rs"]
mod tests;
