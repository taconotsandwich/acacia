#[derive(serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct DotnetGlobalJson {
    sdk: DotnetSdkPolicy,
}

#[derive(serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DotnetSdkPolicy {
    version: String,
    roll_forward: String,
    allow_prerelease: bool,
}

pub(super) const PINNED_GLOBAL_JSON: &str = include_str!("../../../../global.json");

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

/// How a project's existing `global.json` relates to Acacia's pin.
pub(super) enum ProjectDotnetSdkPin {
    /// Acacia's current pin, in any formatting.
    Current,
    /// A pin an older engine wrote: the same keys and policy, an older SDK.
    Stale { previous: String, pinned: String },
    /// A pin a newer engine wrote: the same keys and policy, a newer SDK.
    Newer { project: String, pinned: String },
    /// Anything else. The user owns it.
    Foreign,
}

pub(super) fn classify_project_dotnet_sdk_pin(contents: &[u8]) -> ProjectDotnetSdkPin {
    let Ok(actual) = serde_json::from_slice::<DotnetGlobalJson>(contents) else {
        return ProjectDotnetSdkPin::Foreign;
    };
    let pinned = serde_json::from_str::<DotnetGlobalJson>(PINNED_GLOBAL_JSON)
        .expect("Acacia's checked-in global.json must contain a valid .NET SDK policy");
    if actual == pinned {
        return ProjectDotnetSdkPin::Current;
    }
    let same_policy = actual.sdk.roll_forward == pinned.sdk.roll_forward
        && actual.sdk.allow_prerelease == pinned.sdk.allow_prerelease;
    if !same_policy {
        return ProjectDotnetSdkPin::Foreign;
    }
    let Some(version) = DotnetSdkVersion::parse(&actual.sdk.version) else {
        return ProjectDotnetSdkPin::Foreign;
    };
    let pinned_version = DotnetSdkVersion::parse(&pinned.sdk.version)
        .expect("Acacia's checked-in global.json must pin a stable .NET SDK version");
    match version.cmp(&pinned_version) {
        std::cmp::Ordering::Less => ProjectDotnetSdkPin::Stale {
            previous: actual.sdk.version,
            pinned: pinned.sdk.version,
        },
        std::cmp::Ordering::Greater => ProjectDotnetSdkPin::Newer {
            project: actual.sdk.version,
            pinned: pinned.sdk.version,
        },
        // The same SDK spelled another way, such as with a leading zero.
        std::cmp::Ordering::Equal => ProjectDotnetSdkPin::Foreign,
    }
}

pub(super) const DEFAULT_CSPROJ: &str = include_str!("data/csproj.xml");

pub(super) const DEFAULT_SAMPLE_BEHAVIOUR: &str = include_str!("data/sample_behaviour.cs");

pub(super) const DEFAULT_SLN: &str = include_str!("data/solution.sln");

pub(super) const DEFAULT_PHYSICS: &str = include_str!("data/physics.toml");

pub(super) const DEFAULT_PHYSICS2D: &str = include_str!("data/physics2d.toml");

pub(super) const DEFAULT_RENDER_LAYERS: &str = include_str!("data/render_layers.toml");
pub(super) const DEFAULT_RENDER_PIPELINE: &str = include_str!("data/render_pipeline.toml");
pub(super) const DEFAULT_COLLISION: &str = include_str!("data/collision.toml");

pub(super) const DEFAULT_INPUT: &str = include_str!("data/input.toml");

pub(super) const DEFAULT_AUDIO_MIXER: &str = include_str!("data/audio_mixer.toml");

pub(super) const DEFAULT_AUDIO_MIXER_GRAPH: &str = include_str!("data/audio_mixer_graph.toml");

pub(super) const DEFAULT_PLAYER: &str = include_str!("data/player.toml");

pub(super) const DEFAULT_PERSISTENCE: &str = include_str!("data/persistence.toml");

pub(super) const DEFAULT_TAGS: &str = include_str!("data/tags.toml");
