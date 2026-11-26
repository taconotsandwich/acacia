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
//! Each engine package registers its descriptors when this build tool is
//! compiled with its feature, and a project that enables a package the build
//! tool lacks is refused before packing (see `BuildContext`). The registry is
//! a superset of the project's packages, so a hand-authored component from a
//! package the game disables canonicalizes cleanly and would only fail at
//! player boot as an unknown descriptor id. To fail the build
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
        acacia_node::register_render_layers_node_descriptor(registry);
        acacia_node::register_tags_descriptor(registry);
    });

    #[cfg(feature = "acacia-rendering3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-rendering3d"],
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
            acacia_light3d::register_probe_volume_descriptor(registry);
        },
    );

    #[cfg(feature = "acacia-rendering2d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-rendering2d"],
        |registry| {
            acacia_render2d::camera2d_serde::register_camera2d_descriptor(registry);
            acacia_render2d::sprite_renderer_serde::register_sprite_renderer_descriptor(registry);
            acacia_render2d::sort_serde::register_ysort_descriptor(registry);
            acacia_render2d::sort_serde::register_isometric_sort_descriptor(registry);
            acacia_render2d::sort_serde::register_parallax_layer_descriptor(registry);
        },
    );

    #[cfg(feature = "acacia-animation2d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-animation2d"],
        |registry| {
            acacia_animation2d::node_descriptors::register_animator2d_descriptor(registry);
        },
    );

    #[cfg(feature = "acacia-tilemap")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-tilemap"],
        |registry| {
            acacia_tilemap::register_tilemap_descriptor(registry);
            acacia_tilemap::register_tilemap_animator_descriptor(registry);
        },
    );

    #[cfg(feature = "acacia-tilemap3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-tilemap3d"],
        |registry| {
            acacia_tilemap::tilemap3d::register_tilemap3d_descriptor(registry);
        },
    );

    #[cfg(feature = "acacia-ui")]
    register_owned(&mut registry, &mut owners, &["acacia-ui"], |registry| {
        acacia_ui::register_ui_canvas_descriptor(registry);
    });

    #[cfg(feature = "acacia-graph")]
    register_owned(&mut registry, &mut owners, &["acacia-graph"], |registry| {
        acacia_graph_view_ui::register_graph_view_descriptor(registry);
    });

    #[cfg(feature = "acacia-audio")]
    register_owned(&mut registry, &mut owners, &["acacia-audio"], |registry| {
        acacia_audio::register_audio_source3d_descriptor(registry);
        acacia_audio::register_audio_source2d_descriptor(registry);
        acacia_audio::register_audio_listener3d_descriptor(registry);
        acacia_audio::register_audio_listener2d_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_room_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_portal_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_surface_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_multi_position_emitter_descriptor(
            registry,
        );
    });

    #[cfg(feature = "acacia-animation3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-animation3d"],
        |registry| {
            acacia_animation3d::node_descriptors::register_animation_node_descriptors(registry);
        },
    );

    #[cfg(feature = "acacia-navigation2d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-navigation2d"],
        |registry| {
            acacia_navigation2d::register_navigation2d_node_descriptors(registry);
        },
    );

    #[cfg(feature = "acacia-navigation3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-navigation3d"],
        |registry| {
            acacia_navigation3d::register_navigation3d_node_descriptors(registry);
        },
    );

    #[cfg(feature = "acacia-terrain3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-terrain3d"],
        |registry| {
            acacia_terrain::register_terrain_descriptor(registry);
        },
    );

    #[cfg(feature = "acacia-physics3d")]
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

    #[cfg(feature = "acacia-physics2d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-physics2d"],
        |registry| {
            acacia_physics2d::register_rigidbody_descriptor_2d(registry);
            acacia_physics2d::register_collider_props_descriptor_2d(registry);
            acacia_physics2d::register_character_controller_descriptor_2d(registry);
            acacia_physics2d::register_collider_descriptor_2d(registry);
        },
    );

    #[cfg(feature = "acacia-cloth")]
    register_owned(&mut registry, &mut owners, &["acacia-cloth"], |registry| {
        acacia_cloth::register_cloth_descriptor(registry);
    });

    #[cfg(feature = "acacia-environment3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-environment3d"],
        |registry| {
            acacia_environment::register_atmosphere_descriptor(registry);
            acacia_environment::register_sky_cubemap_descriptor(registry);
            acacia_environment::register_clouds_descriptor(registry);
        },
    );

    // The 2D lights ship in their own package, not acacia-rendering2d.
    #[cfg(feature = "acacia-lighting2d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-lighting2d"],
        |registry| {
            acacia_light2d::node_descriptors::register_ambient_light2d_descriptor(registry);
            acacia_light2d::node_descriptors::register_directional_light2d_descriptor(registry);
            acacia_light2d::node_descriptors::register_point_light2d_descriptor(registry);
            acacia_light2d::node_descriptors::register_shadow_caster2d_descriptor(registry);
        },
    );

    // The vfx crate exposes a combined `register_emitter_descriptors`, but the
    // two dimensions live in distinct packages, so they register separately
    // here (each registers its CPU and GPU particle system).
    #[cfg(feature = "acacia-particles3d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-particles3d"],
        |registry| {
            acacia_particles3d::unstable::register_particle_system_3d_descriptors(registry);
        },
    );

    #[cfg(feature = "acacia-particles2d")]
    register_owned(
        &mut registry,
        &mut owners,
        &["acacia-particles2d"],
        |registry| {
            acacia_particles2d::unstable::register_particle_system_2d_descriptors(registry);
        },
    );

    #[cfg(feature = "acacia-water")]
    register_owned(&mut registry, &mut owners, &["acacia-water"], |registry| {
        acacia_water::register_water_surface_descriptor(registry);
        acacia_water::register_buoyancy_descriptor(registry);
    });

    // Zones are core to every game: the runtime registers Zone2D exactly
    // when it is built with 2D and Zone3D when it is built with 3D, which
    // these packages enable.
    register_owned(
        &mut registry,
        &mut owners,
        &[
            "acacia-rendering2d",
            "acacia-physics2d",
            "acacia-navigation2d",
        ],
        |registry| {
            acacia_zone::register_zone2d_descriptor(registry);
        },
    );

    register_owned(
        &mut registry,
        &mut owners,
        &[
            "acacia-rendering3d",
            "acacia-physics3d",
            "acacia-navigation3d",
        ],
        |registry| {
            acacia_zone::register_zone3d_descriptor(registry);
        },
    );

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
            for key in node.components.keys() {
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
#[path = "../tests/build/authoring_registry/mod.rs"]
mod tests;
