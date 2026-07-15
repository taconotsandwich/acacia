pub(super) const DEFAULT_GITATTRIBUTES: &str = include_str!("data/gitattributes");

pub(super) const DEFAULT_GITCONFIG: &str = include_str!("data/gitconfig");

pub(super) const DEFAULT_GITIGNORE: &str = include_str!("data/gitignore");

pub(super) const DEFAULT_CSPROJ: &str = include_str!("data/csproj.xml");

pub(super) const DEFAULT_SAMPLE_BEHAVIOUR: &str = include_str!("data/sample_behaviour.cs");

pub(super) const DEFAULT_PRE_COMMIT: &str = include_str!("data/pre_commit.sh");

/// 3D-flavored startup world. A `Root` node plus a `Camera` and a
/// `DirectionalLight` child, mirroring `DEFAULT_WORLD_CAMERA2D`'s camera +
/// background seeding so a freshly scaffolded 3D project shows it's rendering
/// (rather than a black Game View) before any mesh is added (finding N1). The
/// camera sits behind the origin on -Z with an identity rotation: local +Z is
/// the node's forward direction (see camera.rs's `view_matrix`), so it already
/// looks back toward the origin without any rotation math. `ClearColor*`
/// matches the 2D template's dark blue-gray for visual parity between the two
/// startup worlds.
pub(super) const DEFAULT_WORLD_CAMERA3D: &str = include_str!("data/world_camera3d.toml");

/// 2D-flavored startup world. One `Root` node and one `Camera` node, both
/// carrying `LocalTransform2D` and explicit `dimension = "2d"` so the loader
/// treats the whole tree as 2D. Background color is a dark blue-gray so a
/// freshly scaffolded project shows it's rendering even before any sprite is
/// added.
pub(super) const DEFAULT_WORLD_CAMERA2D: &str = include_str!("data/world_camera2d.toml");

/// Bare startup world: a single `Root` node with no camera or light. Used when
/// the selected package set has neither `acacia-render2d` nor `acacia-render3d`,
/// so no rendering package supplies the components the seeded 3D or 2D camera
/// trees depend on.
pub(super) const DEFAULT_WORLD_EMPTY3D: &str = include_str!("data/world_empty3d.toml");

pub(super) const DEFAULT_SLN: &str = include_str!("data/solution.sln");

pub(super) const DEFAULT_MATERIAL: &str = include_str!("data/material.toml");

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

pub(super) const DEFAULT_RENDERING_2D: &str = include_str!("data/rendering_2d.toml");

pub(super) const DEFAULT_SORT_LAYERS: &str = include_str!("data/sort_layers.toml");

pub(super) const DEFAULT_TAGS: &str = include_str!("data/tags.toml");

pub(super) const DEFAULT_RENDER_PIPELINE: &str = include_str!("data/render_pipeline.toml");

pub(super) const DEFAULT_RENDERER: &str = include_str!("data/renderer.toml");

pub(super) const SAMPLE_FORWARD_PLUS_RENDERER: &str =
    include_str!("data/sample_forward_plus_renderer.toml");

pub(super) const SAMPLE_DEFERRED_RENDERER: &str =
    include_str!("data/sample_deferred_renderer.toml");

pub(super) const DEFAULT_SHADOW_FEATURE: &str = include_str!("data/shadow_feature.toml");

pub(super) const DEFAULT_OPAQUE_FEATURE: &str = include_str!("data/opaque_feature.toml");

pub(super) const SAMPLE_FORWARD_PLUS_FEATURE: &str =
    include_str!("data/sample_forward_plus_feature.toml");

pub(super) const DEFAULT_SKYBOX_FEATURE: &str = include_str!("data/skybox_feature.toml");

pub(super) const DEFAULT_TONEMAP_FEATURE: &str = include_str!("data/tonemap_feature.toml");

pub(super) const DEFAULT_UI_OVERLAY_FEATURE: &str = include_str!("data/ui_overlay_feature.toml");

pub(super) const DEFAULT_COMPOSITE_FEATURE: &str = include_str!("data/composite_feature.toml");

pub(super) const SAMPLE_GBUFFER_FEATURE: &str = include_str!("data/sample_gbuffer_feature.toml");

pub(super) const SAMPLE_DEPTH_COPY_FEATURE: &str =
    include_str!("data/sample_depth_copy_feature.toml");

pub(super) const SAMPLE_DECAL_FEATURE: &str = include_str!("data/sample_decal_feature.toml");

pub(super) const SAMPLE_SSAO_FEATURE: &str = include_str!("data/sample_ssao_feature.toml");

pub(super) const SAMPLE_DEFERRED_LIGHTING_FEATURE: &str =
    include_str!("data/sample_deferred_lighting_feature.toml");

pub(super) const SAMPLE_SKYBOX_DEFERRED_FEATURE: &str =
    include_str!("data/sample_skybox_deferred_feature.toml");

pub(super) const SAMPLE_BLOOM_FEATURE: &str = include_str!("data/sample_bloom_feature.toml");

pub(super) const SAMPLE_COLOR_GRADING_FEATURE: &str =
    include_str!("data/sample_color_grading_feature.toml");

pub(super) const SAMPLE_TONEMAP_DEFERRED_FEATURE: &str =
    include_str!("data/sample_tonemap_deferred_feature.toml");

pub(super) const SAMPLE_ANTI_ALIASING_FEATURE: &str =
    include_str!("data/sample_anti_aliasing_feature.toml");

pub(super) const SAMPLE_COMPOSITE_DEFERRED_FEATURE: &str =
    include_str!("data/sample_composite_deferred_feature.toml");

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
