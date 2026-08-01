//! The build tool's authoring-side component registry.
//!
//! Players decode only descriptor-id component keys, so the node packer must
//! rewrite authored component names before any node data ships. That rewrite
//! needs every engine package's descriptor schema without booting a runtime
//! app, so this module assembles them directly from each package crate's
//! registration functions. A component missing here cannot be hand-authored
//! in TOML worlds; packing fails loudly rather than shipping a key no player
//! can decode.
//!
//! The registry is a superset of every engine package, so a hand-authored
//! component from a package the game disables canonicalizes cleanly and would
//! only fail at player boot as an unknown descriptor id. To fail the build
//! instead, each registered descriptor is attributed to its owning engine
//! package(s) while the registry is assembled; [`AuthoringComponents`] then
//! validates canonical keys against the project's enabled packages.

use std::collections::{HashMap, HashSet};

use acacia_api_desc::DescriptorId;
use acacia_node::{NodeComponentRegistry, NodeFile};

/// The authoring component registry paired with each descriptor's owning
/// engine package(s), so node packing can reject components a game disables.
pub(super) struct AuthoringComponents {
    pub(super) registry: NodeComponentRegistry,
    owners: HashMap<DescriptorId, &'static [&'static str]>,
}

pub(super) fn authoring_components() -> AuthoringComponents {
    let mut registry = NodeComponentRegistry::new();
    let mut owners: HashMap<DescriptorId, &'static [&'static str]> = HashMap::new();

    // `acacia-core` is always enabled (seeded via REQUIRED_ENGINE_PACKAGE), so
    // core-owned descriptors never trip the gate.
    register_owned(&mut registry, &mut owners, &["acacia-core"], |registry| {
        acacia_node::register_layers_node_descriptor(registry);
    });

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-render3d"],
        |registry| {
            acacia_render3d::camera_serde::register_camera_descriptor(registry);
            acacia_render3d::mesh_renderer_serde::register_mesh_renderer_descriptor(registry);
            acacia_render3d::mesh_filter_serde::register_mesh_filter_descriptor(registry);
            acacia_render3d::node_descriptors::register_skinned_mesh_renderer_descriptor(registry);
            acacia_render3d::node_descriptors::register_billboard_renderer_descriptor(registry);
            acacia_render3d::node_descriptors::register_decal_descriptor(registry);
            acacia_light3d::node_descriptors::register_directional_light_descriptor(registry);
            acacia_light3d::node_descriptors::register_point_light_descriptor(registry);
            acacia_light3d::node_descriptors::register_spot_light_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-render2d"],
        |registry| {
            acacia_render2d::camera2d_serde::register_camera2d_descriptor(registry);
            acacia_render2d::sprite_renderer_serde::register_sprite_renderer_descriptor(registry);
            acacia_animation2d::node_descriptors::register_animator2d_descriptor(registry);
            acacia_render2d::sort_serde::register_ysort_descriptor(registry);
            acacia_render2d::sort_serde::register_isometric_sort_descriptor(registry);
            acacia_render2d::sort_serde::register_parallax_layer_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-tilemap"],
        |registry| {
            acacia_tilemap::register_tilemap_descriptor(registry);
            acacia_tilemap::register_tilemap_animator_descriptor(registry);
        },
    );

    register_owned(&mut registry, &mut owners, &["acacia-ui"], |registry| {
        acacia_ui::register_ui_canvas_descriptor(registry);
    });

    register_owned(&mut registry, &mut owners, &["acacia-graph"], |registry| {
        acacia_graph_view_ui::register_graph_view_descriptor(registry);
    });

    register_owned(&mut registry, &mut owners, &["acacia-audio"], |registry| {
        acacia_audio::register_audio_source3d_descriptor(registry);
        acacia_audio::register_audio_source2d_descriptor(registry);
        acacia_audio::register_audio_listener3d_descriptor(registry);
        acacia_audio::register_audio_listener2d_descriptor(registry);
    });

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-animation3d"],
        |registry| {
            acacia_animation3d::node_descriptors::register_animation_node_descriptors(registry);
        },
    );

    // The navigation crate registers all eight descriptors unconditionally under
    // either dimension package, so a build that decodes them fine only needs one
    // of the two nav packages enabled (any-of attribution).
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-navigation2d", "acacia-navigation3d"],
        |registry| {
            acacia_navigation::register_nav_mesh_surface_descriptor(registry);
            acacia_navigation::register_nav_mesh_surface_2d_descriptor(registry);
            acacia_navigation::register_nav_mesh_agent_descriptor(registry);
            acacia_navigation::register_nav_mesh_agent_2d_descriptor(registry);
            acacia_navigation::register_nav_mesh_obstacle_descriptor(registry);
            acacia_navigation::register_nav_mesh_obstacle_2d_descriptor(registry);
            acacia_navigation::register_nav_mesh_area_modifier_descriptor(registry);
            acacia_navigation::register_off_mesh_link_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-terrain"],
        |registry| {
            acacia_terrain::register_terrain_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-physics3d"],
        |registry| {
            acacia_physics3d::register_collider_descriptor(registry);
            acacia_physics3d::register_collider_props_descriptor(registry);
            acacia_physics3d::register_rigidbody_descriptor(registry);
            acacia_physics3d::register_character_controller_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-physics2d"],
        |registry| {
            acacia_physics2d::register_rigidbody_descriptor_2d(registry);
            acacia_physics2d::register_layers2d_descriptor_2d(registry);
            acacia_physics2d::register_collider_props_descriptor_2d(registry);
            acacia_physics2d::register_character_controller_descriptor_2d(registry);
            acacia_physics2d::register_collider_descriptor_2d(registry);
        },
    );

    register_owned(&mut registry, &mut owners, &["acacia-cloth"], |registry| {
        acacia_cloth::register_cloth_descriptor(registry);
    });

    // The 2D lights ship in their own package, not acacia-render2d.
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-light2d"],
        |registry| {
            acacia_light2d::node_descriptors::register_ambientlight2d_descriptor(registry);
            acacia_light2d::node_descriptors::register_directionallight2d_descriptor(registry);
            acacia_light2d::node_descriptors::register_pointlight2d_descriptor(registry);
            acacia_light2d::node_descriptors::register_shadowcaster2d_descriptor(registry);
        },
    );

    // The vfx crate exposes a combined `register_emitter_descriptors`, but the
    // two emitters live in distinct packages, so they register separately here.
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-particles3d"],
        |registry| {
            acacia_vfx::register_particle_emitter_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-particles2d"],
        |registry| {
            acacia_vfx::register_particle_emitter_2d_descriptor(registry);
        },
    );

    register_owned(&mut registry, &mut owners, &["acacia-video"], |registry| {
        acacia_video::register_video_descriptors(registry);
    });

    AuthoringComponents { registry, owners }
}

/// Register the descriptors added by `register` and attribute every newly
/// added descriptor id to `packages`. Snapshotting the registry's ids before
/// and after the call means a package's registration functions do not have to
/// enumerate the exact descriptors they produce.
fn register_owned(
    registry: &mut NodeComponentRegistry,
    owners: &mut HashMap<DescriptorId, &'static [&'static str]>,
    packages: &'static [&'static str],
    register: impl FnOnce(&mut NodeComponentRegistry),
) {
    let before: HashSet<DescriptorId> = registry
        .descriptors()
        .map(|descriptor| descriptor.descriptor.id)
        .collect();
    register(registry);
    for descriptor in registry.descriptors() {
        let id = descriptor.descriptor.id;
        if !before.contains(&id) {
            owners.insert(id, packages);
        }
    }
}

impl AuthoringComponents {
    /// Report every canonical component whose owning engine package(s) are all
    /// disabled. Runs after canonicalization, so keys are descriptor ids. Keys
    /// with no owners entry (script/native-plugin components) pass through:
    /// the packer already validated those elsewhere.
    pub(super) fn validate_enabled_packages(
        &self,
        node_file: &NodeFile,
        is_enabled: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let mut issues = Vec::new();
        for node in &node_file.nodes {
            for (key, _value) in node.components.iter() {
                let Ok(descriptor_id) = key.parse::<DescriptorId>() else {
                    continue;
                };
                let Some(owners) = self.owners.get(&descriptor_id) else {
                    continue;
                };
                if owners.iter().any(|owner| is_enabled(owner)) {
                    continue;
                }
                let component = self
                    .registry
                    .get_by_descriptor_id(descriptor_id)
                    .map(|descriptor| descriptor.name)
                    .unwrap_or("<unknown>");
                let requirement = if let [only] = owners {
                    format!("the disabled engine package '{only}'")
                } else {
                    let names = owners
                        .iter()
                        .map(|owner| format!("'{owner}'"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("one of the disabled engine packages {names}")
                };
                issues.push(format!(
                    "component '{component}' on node '{}' requires {requirement}; \
                     add it to [engine.packages] enabled in acacia.toml",
                    node.name
                ));
            }
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the assembly against silent re-export or feature-gate drift:
    /// every hand-authorable component name a 2D or 3D world can use must
    /// resolve to a descriptor with a stable id.
    #[test]
    fn authoring_registry_resolves_authorable_component_names() {
        let registry = authoring_components().registry;
        for name in [
            "Layers",
            "Camera3D",
            "MeshRenderer3D",
            "Camera2D",
            "SpriteRenderer2D",
            "Animator2D",
            "Tilemap",
            "TilemapAnimator",
            "UICanvas",
            "AudioSource2D",
            "AudioSource3D",
            "NavMeshAgent",
            "Terrain",
            "Rigidbody3D",
            "Rigidbody2D",
            "Cloth3D",
            "PointLight2D",
            "ParticleEmitter",
            "ParticleEmitter2D",
            "VideoPlayer",
        ] {
            let descriptor = registry
                .get_by_name(name)
                .unwrap_or_else(|| panic!("'{name}' must be registered for authoring"));
            assert_eq!(
                descriptor.descriptor.id,
                descriptor.component_descriptor.key.descriptor_id(),
                "'{name}' descriptor id must derive from its key"
            );
        }
    }

    #[test]
    fn every_descriptor_has_an_owning_package() {
        let authoring = authoring_components();
        for descriptor in authoring.registry.descriptors() {
            assert!(
                authoring.owners.contains_key(&descriptor.descriptor.id),
                "descriptor '{}' has no owning engine package",
                descriptor.name
            );
        }
    }

    #[test]
    fn every_owner_is_a_catalog_engine_package() {
        let authoring = authoring_components();
        let catalog = acacia_engine_packages::catalog();
        for packages in authoring.owners.values() {
            for package in *packages {
                assert!(
                    *package == "acacia-core" || catalog.iter().any(|spec| spec.id == *package),
                    "owner '{package}' is not a catalog engine package"
                );
            }
        }
    }

    #[test]
    fn spot_check_descriptor_attributions() {
        let authoring = authoring_components();
        let owner_of = |name: &str| -> &[&str] {
            let id = authoring
                .registry
                .get_by_name(name)
                .unwrap_or_else(|| panic!("'{name}' must be registered"))
                .descriptor
                .id;
            authoring
                .owners
                .get(&id)
                .copied()
                .unwrap_or_else(|| panic!("'{name}' must be attributed to a package"))
        };
        // 2D lights are their own package, not render2d.
        assert_eq!(owner_of("PointLight2D"), &["acacia-light2d"][..]);
        assert_eq!(owner_of("Camera3D"), &["acacia-render3d"][..]);
        // The 3D emitter is particles3d only.
        assert_eq!(owner_of("ParticleEmitter"), &["acacia-particles3d"][..]);
        assert_eq!(
            owner_of("NavMeshAgent"),
            &["acacia-navigation2d", "acacia-navigation3d"][..]
        );
        assert_eq!(owner_of("Layers"), &["acacia-core"][..]);
    }

    #[test]
    fn validate_enabled_packages_gates_on_owner_availability() {
        let authoring = authoring_components();
        let authored = r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = 1

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "MainCamera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#;
        let node_file = acacia_node::parse_node_file(authored).unwrap();
        let (canonical, issues) =
            acacia_node::canonicalize_node_components(&node_file, &authoring.registry);
        assert!(
            issues.is_empty(),
            "unexpected canonicalize issues: {issues:?}"
        );

        let enabled =
            authoring.validate_enabled_packages(&canonical, |package| package == "acacia-render2d");
        assert!(
            enabled.is_empty(),
            "an enabled owner must pass: {enabled:?}"
        );

        let disabled = authoring.validate_enabled_packages(&canonical, |_| false);
        assert_eq!(disabled.len(), 1, "{disabled:?}");
        let message = &disabled[0];
        assert!(
            message.contains("Camera2D"),
            "names the component: {message}"
        );
        assert!(message.contains("MainCamera"), "names the node: {message}");
        assert!(
            message.contains("acacia-render2d"),
            "names the package: {message}"
        );
        assert!(
            message.contains("[engine.packages]"),
            "hints at the acacia.toml fix: {message}"
        );
    }
}
