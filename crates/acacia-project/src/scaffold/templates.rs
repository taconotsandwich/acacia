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

pub(super) fn has_pinned_dotnet_sdk_policy(contents: &[u8]) -> bool {
    let Ok(actual) = serde_json::from_slice::<DotnetGlobalJson>(contents) else {
        return false;
    };
    let expected = serde_json::from_str::<DotnetGlobalJson>(PINNED_GLOBAL_JSON)
        .expect("Acacia's checked-in global.json must contain a valid .NET SDK policy");
    actual == expected
}

pub(super) const DEFAULT_CSPROJ: &str = include_str!("data/csproj.xml");

pub(super) const DEFAULT_SAMPLE_BEHAVIOUR: &str = include_str!("data/sample_behaviour.cs");

pub(super) const DEFAULT_SLN: &str = include_str!("data/solution.sln");

pub(super) const DEFAULT_PHYSICS: &str = include_str!("data/physics.toml");

pub(super) const DEFAULT_PHYSICS2D: &str = include_str!("data/physics2d.toml");

pub(super) const DEFAULT_RENDER_LAYERS: &str = include_str!("data/render_layers.toml");
pub(super) const DEFAULT_COLLISION: &str = include_str!("data/collision.toml");

pub(super) const DEFAULT_INPUT: &str = include_str!("data/input.toml");

pub(super) const DEFAULT_AUDIO_MIXER: &str = include_str!("data/audio_mixer.toml");

pub(super) const DEFAULT_AUDIO_MIXER_GRAPH: &str = include_str!("data/audio_mixer_graph.toml");

pub(super) const DEFAULT_PLAYER: &str = include_str!("data/player.toml");

pub(super) const DEFAULT_PERSISTENCE: &str = include_str!("data/persistence.toml");

pub(super) const DEFAULT_EDITOR: &str = include_str!("data/editor.toml");

pub(super) const DEFAULT_TAGS: &str = include_str!("data/tags.toml");
