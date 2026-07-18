pub(super) const DEFAULT_CSPROJ: &str = include_str!("data/csproj.xml");

pub(super) const DEFAULT_SAMPLE_BEHAVIOUR: &str = include_str!("data/sample_behaviour.cs");

pub(super) const DEFAULT_SLN: &str = include_str!("data/solution.sln");

pub(super) const DEFAULT_PHYSICS: &str = include_str!("data/physics.toml");

pub(super) const DEFAULT_PHYSICS2D: &str = include_str!("data/physics2d.toml");

pub(super) const DEFAULT_LAYERS: &str = include_str!("data/layers.toml");

pub(super) const DEFAULT_INPUT: &str = include_str!("data/input.toml");

pub(super) const DEFAULT_AUDIO_MIXER: &str = include_str!("data/audio_mixer.toml");

pub(super) const DEFAULT_AUDIO_MIXER_GRAPH: &str = include_str!("data/audio_mixer_graph.toml");

pub(super) const DEFAULT_TERRAIN: &str = include_str!("data/terrain.toml");

pub(super) const DEFAULT_PLAYER: &str = include_str!("data/player.toml");

pub(super) const DEFAULT_PERSISTENCE: &str = include_str!("data/persistence.toml");

pub(super) const DEFAULT_EDITOR: &str = include_str!("data/editor.toml");

pub(super) const DEFAULT_TAGS: &str = include_str!("data/tags.toml");

pub(super) fn to_pascal_case(s: &str) -> String {
    s.split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}
