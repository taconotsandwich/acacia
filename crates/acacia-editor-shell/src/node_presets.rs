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
//! The built-in editor manifest harvests only the headless engine plugins, which
//! do not include the 2D sprite plugin, so `SpriteRenderer2D` / `Camera2D` are
//! deliberately absent here -- adding them would require harvesting `SpritePlugin`
//! into the manifest (engine scope), and the drift guard above would otherwise
//! fail the build.

/// A typed-node creation preset.
pub struct NodePreset {
    /// Stable identifier sent across the Slint bridge from the menu row.
    pub key: &'static str,
    /// Base name for the new node, auto-uniquified by the state layer
    /// ("Camera", "Camera 2", ...).
    pub base_name: &'static str,
    /// Manifest component names attached to the node, in order.
    pub components: &'static [&'static str],
}

/// All presets, in menu order. Grouped render-objects, lights, then misc; the
/// menu inserts separators between groups (see `hierarchy.slint`).
pub const NODE_PRESETS: &[NodePreset] = &[
    NodePreset {
        key: "camera",
        base_name: "Camera",
        components: &["Camera3D"],
    },
    NodePreset {
        key: "mesh-object",
        base_name: "Mesh",
        components: &["MeshFilter3D", "MeshRenderer3D"],
    },
    NodePreset {
        key: "directional-light",
        base_name: "Directional Light",
        components: &["DirectionalLight3D"],
    },
    NodePreset {
        key: "point-light",
        base_name: "Point Light",
        components: &["PointLight3D"],
    },
    NodePreset {
        key: "spot-light",
        base_name: "Spot Light",
        components: &["SpotLight3D"],
    },
    NodePreset {
        key: "particles",
        base_name: "Particles",
        components: &["ParticleEmitter"],
    },
    NodePreset {
        key: "audio-source",
        base_name: "Audio Source",
        components: &["AudioSource3D"],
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
}
