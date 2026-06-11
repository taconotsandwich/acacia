//! Typed-node creation presets for the hierarchy "Create" menu.
//!
//! Each preset spawns a node pre-fitted with a fixed component set as one
//! undoable action (see `EditorService::create_scene_node_with_preset`). The
//! shell's create handler resolves a stable `key` (sent from the matching menu
//! row in `hierarchy.slint`) to a base name + component list, then calls the
//! service. The user-facing labels live in the Slint menu so the rows can be
//! tooltipped and ordered there; this table owns only what the create action
//! needs. Component names must match the descriptor manifest
//! (`build_builtin_manifest`); an unknown name is rejected by the state layer
//! without mutating the scene, so a typo here fails loudly rather than silently
//! producing a bare node (see `every_preset_component_is_in_the_builtin_manifest`).
//!
//! The built-in editor manifest now harvests the 2D family (`SpritePlugin` et
//! al.), so the `Sprite` (`SpriteRenderer2D`) and `Camera 2D` (`Camera2D`)
//! presets resolve against it like the 3D ones.

use acacia_editor::state::NodeDimension;

/// A typed-node creation preset.
pub struct NodePreset {
    /// Stable identifier sent across the Slint bridge from the menu row.
    pub key: &'static str,
    /// Base name for the new node, auto-uniquified by the state layer
    /// ("Camera", "Camera 2", ...).
    pub base_name: &'static str,
    /// Manifest component names attached to the node, in order.
    pub components: &'static [&'static str],
    /// Spatial dimension of the created node. A 2D preset makes the state layer
    /// attach an identity `transform_2d` (the engine's 2D marker) and, when the
    /// selected parent has a different dimension, create the node at top level
    /// rather than producing an invalid mixed-dimension hierarchy.
    pub dimension: NodeDimension,
}

/// All presets, in menu order. Grouped render-objects, lights, then misc; the
/// menu inserts separators between groups (see `hierarchy.slint`).
pub const NODE_PRESETS: &[NodePreset] = &[
    NodePreset {
        key: "camera",
        base_name: "Camera",
        components: &["Camera3D"],
        dimension: NodeDimension::D3,
    },
    NodePreset {
        key: "camera-2d",
        base_name: "Camera 2D",
        components: &["Camera2D"],
        dimension: NodeDimension::D2,
    },
    NodePreset {
        key: "mesh-object",
        base_name: "Mesh",
        components: &["MeshFilter3D", "MeshRenderer3D"],
        dimension: NodeDimension::D3,
    },
    NodePreset {
        key: "sprite",
        base_name: "Sprite",
        components: &["SpriteRenderer2D"],
        dimension: NodeDimension::D2,
    },
    NodePreset {
        key: "directional-light",
        base_name: "Directional Light",
        components: &["DirectionalLight3D"],
        dimension: NodeDimension::D3,
    },
    NodePreset {
        key: "point-light",
        base_name: "Point Light",
        components: &["PointLight3D"],
        dimension: NodeDimension::D3,
    },
    NodePreset {
        key: "spot-light",
        base_name: "Spot Light",
        components: &["SpotLight3D"],
        dimension: NodeDimension::D3,
    },
    NodePreset {
        key: "particles",
        base_name: "Particles",
        components: &["ParticleEmitter"],
        dimension: NodeDimension::D3,
    },
    NodePreset {
        key: "audio-source",
        base_name: "Audio Source",
        components: &["AudioSource3D"],
        dimension: NodeDimension::D3,
    },
];

/// Look up a preset by its stable bridge key.
pub fn preset_for_key(key: &str) -> Option<&'static NodePreset> {
    NODE_PRESETS.iter().find(|preset| preset.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_editor_manifest::build_builtin_manifest;
    use std::collections::HashSet;

    #[test]
    fn preset_keys_and_metadata_are_well_formed() {
        let mut seen = HashSet::new();
        for preset in NODE_PRESETS {
            assert!(
                seen.insert(preset.key),
                "duplicate preset key '{}'",
                preset.key
            );
            assert!(
                !preset.base_name.is_empty(),
                "preset '{}' has no base name",
                preset.key
            );
            assert!(
                !preset.components.is_empty(),
                "preset '{}' has no components",
                preset.key
            );
        }
    }

    #[test]
    fn preset_lookup_round_trips() {
        for preset in NODE_PRESETS {
            let found = preset_for_key(preset.key).expect("preset resolves by its own key");
            assert_eq!(found.key, preset.key);
        }
        assert!(preset_for_key("does-not-exist").is_none());
    }

    #[test]
    fn every_preset_component_is_in_the_builtin_manifest() {
        let manifest = build_builtin_manifest();
        let known: HashSet<&str> = manifest
            .components
            .iter()
            .map(|descriptor| descriptor.name.as_str())
            .collect();
        for preset in NODE_PRESETS {
            for component in preset.components {
                assert!(
                    known.contains(component),
                    "preset '{}' references unknown component '{}'",
                    preset.key,
                    component
                );
            }
        }
    }

    /// End-to-end Add Component flow through the *real* built-in manifest: a
    /// `SpriteRenderer2D` (the `Sprite` preset's component) must attach to a node
    /// and land in the serialized node file carrying its seeded defaults. This is
    /// the proof the 2D harvest actually wired the picker — before `SpritePlugin`
    /// joined the manifest this attach failed with `UnknownComponent`.
    #[test]
    fn attach_sprite_renderer_2d_through_builtin_manifest() {
        use acacia_editor::state::{EditorState, SceneNode};
        use acacia_node::{NodeHeader, NodeSettings};
        use uuid::Uuid;

        let mut state = EditorState::default();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: "main".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        };
        state.set_scene_document("assets/scenes/main.acacia", &header);
        state.set_component_manifest(build_builtin_manifest());

        let node_id = Uuid::new_v4().to_string();
        state.set_scene_nodes(vec![SceneNode::new(node_id.clone(), "Hero")]);

        state
            .attach_component_to_node(&node_id, "SpriteRenderer2D")
            .expect("SpriteRenderer2D must attach via the built-in manifest");

        let node_file = state.to_node_file().expect("scene serializes");
        let table = node_file.nodes[0]
            .components
            .get("SpriteRenderer2D")
            .and_then(toml::Value::as_table)
            .expect("attached node carries a SpriteRenderer2D table");
        // The descriptor's seeded defaults flow through the attach: a fresh
        // sprite arrives Visible (not the all-zero `false` a missing default_fn
        // would have produced).
        assert_eq!(table.get("Visible"), Some(&toml::Value::Boolean(true)));
    }
}
