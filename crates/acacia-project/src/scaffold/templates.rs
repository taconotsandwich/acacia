use std::collections::BTreeMap;

#[derive(serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct RepoGlobalJson {
    sdk: DotnetSdkPolicy,
}

#[derive(serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct ProjectGlobalJson {
    sdk: DotnetSdkPolicy,
    #[serde(rename = "msbuild-sdks")]
    msbuild_sdks: BTreeMap<String, String>,
}

#[derive(serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DotnetSdkPolicy {
    version: String,
    roll_forward: String,
    allow_prerelease: bool,
}

pub(super) const PINNED_GLOBAL_JSON: &str = include_str!("../../../../global.json");
pub(super) const ACACIA_SDK_PACKAGE_ID: &str = "Acacia.Sdk";
/// Version of the `Acacia.Sdk` MSBuild project SDK pinned in scaffolded `global.json` files.
pub const ACACIA_SDK_VERSION: &str = acacia_engine_identity::ENGINE_VERSION;

/// Canonical `global.json` written for every C# project and package: pins
/// Acacia's exact .NET SDK policy and the matching `Acacia.Sdk` MSBuild SDK version.
pub fn pinned_project_global_json() -> String {
    let repo: RepoGlobalJson = serde_json::from_str(PINNED_GLOBAL_JSON)
        .expect("Acacia's checked-in global.json must contain a valid .NET SDK policy");
    let sdk_version = ACACIA_SDK_VERSION;
    format!(
        r#"{{
  "sdk": {{
    "version": "{}",
    "rollForward": "{}",
    "allowPrerelease": {}
  }},
  "msbuild-sdks": {{
    "{ACACIA_SDK_PACKAGE_ID}": "{sdk_version}"
  }}
}}
"#,
        repo.sdk.version, repo.sdk.roll_forward, repo.sdk.allow_prerelease
    )
}

/// A .NET SDK version, ordered field by field: 10.0.401 is major 10, minor 0,
/// feature band 4, patch 1.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct DotnetSdkVersion {
    major: u32,
    minor: u32,
    feature_band: u32,
    patch: u32,
}

impl DotnetSdkVersion {
    /// Parse a stable `major.minor.bandpatch` version; anything else is `None`.
    fn parse(version: &str) -> Option<Self> {
        fn number(part: Option<&str>) -> Option<u32> {
            let part = part.filter(|part| !part.is_empty())?;
            if !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        }
        let mut parts = version.split('.');
        let major = number(parts.next())?;
        let minor = number(parts.next())?;
        let band_and_patch = number(parts.next())?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            feature_band: band_and_patch / 100,
            patch: band_and_patch % 100,
        })
    }
}

/// A `major.minor.patch` version for comparing `Acacia.Sdk` pins.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SimpleSemver {
    major: u32,
    minor: u32,
    patch: u32,
}

impl SimpleSemver {
    fn parse(version: &str) -> Option<Self> {
        fn number(part: Option<&str>) -> Option<u32> {
            let part = part.filter(|part| !part.is_empty())?;
            if !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        }
        let mut parts = version.split('.');
        let major = number(parts.next())?;
        let minor = number(parts.next())?;
        let patch = number(parts.next())?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self { major, minor, patch })
    }
}

/// How a project's existing `global.json` relates to Acacia's pin.
pub(super) enum ProjectDotnetSdkPin {
    /// Acacia's current pin, in any formatting.
    Current,
    /// A pin a newer engine wrote: the same keys and policy, a newer .NET SDK or `Acacia.Sdk`.
    Newer { project: String, pinned: String },
    /// Anything else. The user owns it.
    Foreign,
}

pub(super) fn classify_project_dotnet_sdk_pin(contents: &[u8]) -> ProjectDotnetSdkPin {
    let Ok(actual) = serde_json::from_slice::<ProjectGlobalJson>(contents) else {
        return ProjectDotnetSdkPin::Foreign;
    };
    let pinned: ProjectGlobalJson =
        serde_json::from_str(&pinned_project_global_json()).expect("Acacia's pinned project global.json must parse");
    if actual == pinned {
        return ProjectDotnetSdkPin::Current;
    }
    let same_policy = actual.sdk.roll_forward == pinned.sdk.roll_forward
        && actual.sdk.allow_prerelease == pinned.sdk.allow_prerelease;
    if !same_policy {
        return ProjectDotnetSdkPin::Foreign;
    }
    if actual.msbuild_sdks.len() != 1 || !actual.msbuild_sdks.contains_key(ACACIA_SDK_PACKAGE_ID) {
        return ProjectDotnetSdkPin::Foreign;
    }
    let Some(actual_dotnet) = DotnetSdkVersion::parse(&actual.sdk.version) else {
        return ProjectDotnetSdkPin::Foreign;
    };
    let pinned_dotnet = DotnetSdkVersion::parse(&pinned.sdk.version)
        .expect("Acacia's checked-in global.json must pin a stable .NET SDK version");
    if actual_dotnet > pinned_dotnet {
        return ProjectDotnetSdkPin::Newer {
            project: actual.sdk.version,
            pinned: pinned.sdk.version,
        };
    }
    if actual_dotnet == pinned_dotnet && actual.sdk.version == pinned.sdk.version {
        let actual_acacia = actual.msbuild_sdks[ACACIA_SDK_PACKAGE_ID].as_str();
        let pinned_acacia = pinned.msbuild_sdks[ACACIA_SDK_PACKAGE_ID].as_str();
        if let (Some(actual_ver), Some(pinned_ver)) =
            (SimpleSemver::parse(actual_acacia), SimpleSemver::parse(pinned_acacia))
            && actual_ver > pinned_ver
        {
            return ProjectDotnetSdkPin::Newer {
                project: format!("{ACACIA_SDK_PACKAGE_ID} {actual_acacia}"),
                pinned: format!("{ACACIA_SDK_PACKAGE_ID} {pinned_acacia}"),
            };
        }
    }
    ProjectDotnetSdkPin::Foreign
}

pub(super) const DEFAULT_CSPROJ: &str = include_str!("data/csproj.xml");

pub(super) const DEFAULT_SAMPLE_BEHAVIOUR: &str = include_str!("data/sample_behaviour.cs");

pub(super) const DEFAULT_SLN: &str = include_str!("data/solution.sln");

pub(super) const DEFAULT_PHYSICS3D: &str = include_str!("data/physics3d.toml");

pub(super) const DEFAULT_PHYSICS2D: &str = include_str!("data/physics2d.toml");

pub(super) const DEFAULT_RENDER_LAYERS: &str = include_str!("data/render_layers.toml");
pub(super) const DEFAULT_SORT_LAYERS: &str = include_str!("data/sort_layers.toml");
pub(super) const DEFAULT_RENDER_PIPELINE: &str = include_str!("data/render_pipeline.toml");
pub(super) const DEFAULT_COLLISION: &str = include_str!("data/collision.toml");

pub(super) const DEFAULT_INPUT: &str = include_str!("data/input.toml");

pub(super) const DEFAULT_AUDIO_MIXER: &str = include_str!("data/audio_mixer.acaciadata");

pub(super) const DEFAULT_PLAYER: &str = include_str!("data/player.toml");

pub(super) const DEFAULT_PERSISTENCE: &str = include_str!("data/persistence.toml");

pub(super) const DEFAULT_TAGS: &str = include_str!("data/tags.toml");
