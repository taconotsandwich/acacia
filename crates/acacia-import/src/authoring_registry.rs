//! The authoring component registry: every compiled engine package's node
//! component descriptors, assembled without booting a runtime app.
//!
//! Players decode only descriptor-id component keys, so authored component
//! names are rewritten into that form before node data reaches any player: the
//! node importer canonicalizes every `.acacia` source it packs, and the build
//! tool checks authored worlds against the same registry. That rewrite needs
//! every engine package's descriptor schema, so this module assembles them
//! directly from each package crate's registration functions. A component
//! missing here cannot be hand-authored in TOML; importing or packing a node
//! that names it fails rather than producing a key no player can decode.
//!
//! Each engine package registers its descriptors when this crate is compiled
//! with its feature. The registry is a superset of a project's packages, so a
//! hand-authored component from a package the game disables canonicalizes
//! cleanly and would only fail at player boot as an unknown descriptor id. To
//! let a build fail instead, each registered descriptor is attributed to its
//! owning engine package(s) while the registry is assembled;
//! [`AuthoringComponents::validate_enabled_packages`] then checks canonical
//! keys against the project's enabled packages.

use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_api_desc::{DescriptorId, RoleScope};
use acacia_asset::RuntimeRole;
use acacia_node::{
    NodeComponentDescriptor, NodeComponentRegistry, NodeFile, RoleIssue, UnloadedComponent, nodes_outside_role,
    remove_nodes,
};
use uuid::Uuid;

/// The authoring component registry paired with each descriptor's owning
/// engine package(s), so a build can reject components a game disables.
pub struct AuthoringComponents {
    registry: NodeComponentRegistry,
    owners: HashMap<DescriptorId, &'static [&'static str]>,
}

/// What a game of one role leaves out of a node file
/// ([`AuthoringComponents::outside_role`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutsideRole {
    /// Each node outside the role, with the node whose
    /// [`NodeRole`](acacia_node::NodeRole) puts it there: itself, or one above
    /// it.
    pub nodes: HashMap<Uuid, Uuid>,
    /// The components outside the role of each other node, by the key the
    /// file holds them under. A node without any has no entry.
    pub components: HashMap<Uuid, HashMap<String, OutsideComponent>>,
    /// The roles that are wrong for any game, parents before children.
    pub issues: Vec<RoleIssue>,
}

/// A component a game of one role does not load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutsideComponent {
    pub name: &'static str,
    /// The engine packages that own the component, when it is outside because
    /// the game has none of them; `None` when its descriptor names the other
    /// role.
    pub packages: Option<&'static [&'static str]>,
}

/// Every package whose runtime turns on `dimension-2d`: a role running any of
/// them has the 2D core components (transforms, splines, zones).
const PACKAGES_2D: &[&str] = &[
    "acacia-rendering2d",
    "acacia-physics2d",
    "acacia-navigation2d",
    "acacia-tilemap",
    "acacia-terrain2d",
    "acacia-particles2d",
    "acacia-lighting2d",
    "acacia-animation2d",
];
/// Every package whose runtime turns on `dimension-3d`.
const PACKAGES_3D: &[&str] = &[
    "acacia-rendering3d",
    "acacia-physics3d",
    "acacia-navigation3d",
    "acacia-tilemap3d",
    "acacia-terrain3d",
    "acacia-particles3d",
    "acacia-cloth",
    "acacia-environment3d",
    "acacia-water",
    "acacia-import-fbx",
    "acacia-import-gltf",
    "acacia-import-obj",
];

/// Assemble the descriptors of every engine package this crate is compiled
/// with, each attributed to its owning package(s).
pub fn authoring_components() -> AuthoringComponents {
    let mut seed_app = acacia_app::App::new();
    acacia_node::ensure_node_runtime(&mut seed_app.world);
    let mut registry = seed_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap_or_default();
    let mut owners: HashMap<DescriptorId, &'static [&'static str]> = HashMap::new();

    // `ensure_node_runtime` registers the core node descriptors (`Disabled`,
    // `RenderLayers`, `Tags`, `NodeRole`) and the dimension transform
    // descriptors.
    for descriptor in registry.descriptors() {
        let packages: &'static [&'static str] = match descriptor.name {
            "Transform2D" | "WorldTransform2D" => PACKAGES_2D,
            "Transform3D" | "WorldTransform3D" => PACKAGES_3D,
            _ => &["acacia-core"],
        };
        owners.insert(descriptor.descriptor.id, packages);
    }

    // Splines are core node components, in every game whose runtime has
    // their dimension, as zones are.
    register_owned(&mut registry, &mut owners, PACKAGES_2D, |registry| {
        acacia_spline::engine::register_spline2d_node_descriptor(registry);
    });
    register_owned(&mut registry, &mut owners, PACKAGES_3D, |registry| {
        acacia_spline::engine::register_spline3d_node_descriptor(registry);
    });

    #[cfg(feature = "acacia-rendering")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering"], |registry| {
        acacia_render::register_text_renderer_descriptor(registry);
        acacia_render::register_camera_render_overrides_descriptor(registry);
        acacia_gizmos::register_gizmo_renderer_descriptors(registry);
    });

    #[cfg(feature = "acacia-rendering3d")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering3d"], |registry| {
        acacia_render3d::camera_serde::register_camera_descriptor(registry);
        acacia_render3d::mesh_renderer_serde::register_mesh_renderer_descriptor(registry);
        acacia_render3d::mesh_filter_serde::register_mesh_filter_descriptor(registry);
        acacia_render3d::node_descriptors::register_skinned_mesh_renderer_descriptor(registry);
        acacia_render3d::node_descriptors::register_billboard_renderer_descriptor(registry);
        acacia_render3d::node_descriptors::register_decal_descriptor(registry);
        acacia_line::node_descriptors::register_line_renderer_descriptor(registry);
        acacia_line::node_descriptors::register_trail_renderer_descriptor(registry);
        let mut light_app = acacia_app::App::new();
        light_app.world.insert_resource(std::mem::take(registry));
        light_app.add_plugin(acacia_light3d::LightPlugin3D);
        *registry = light_app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap_or_default();
    });

    #[cfg(feature = "acacia-rendering2d")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering2d"], |registry| {
        acacia_render2d::camera2d_serde::register_camera_2d_descriptor(registry);
        acacia_render2d::sprite_renderer_serde::register_sprite_renderer_descriptor(registry);
        acacia_render2d::sort_serde::register_ysort_descriptor(registry);
        acacia_render2d::sort_serde::register_isometric_sort_descriptor(registry);
        acacia_render2d::sort_serde::register_parallax_layer_descriptor(registry);
    });

    #[cfg(feature = "acacia-animation2d")]
    register_owned(&mut registry, &mut owners, &["acacia-animation2d"], |registry| {
        acacia_animation2d::node_descriptors::register_animation_2d_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-tilemap")]
    register_owned(&mut registry, &mut owners, &["acacia-tilemap"], |registry| {
        acacia_tilemap::register_tilemap_2d_descriptor(registry);
        acacia_tilemap::register_tilemap_animator_descriptor(registry);
    });

    #[cfg(feature = "acacia-tilemap3d")]
    register_owned(&mut registry, &mut owners, &["acacia-tilemap3d"], |registry| {
        acacia_tilemap3d::register_tilemap_3d_descriptor(registry);
    });

    #[cfg(feature = "acacia-ui")]
    register_owned(&mut registry, &mut owners, &["acacia-ui"], |registry| {
        acacia_ui::register_ui_canvas_descriptor(registry);
    });

    // Every audio component belongs to a dimension: the sources and listeners
    // to theirs, the rooms to the zones of either. Without a 2D or 3D package,
    // the audio package registers none.
    #[cfg(all(feature = "acacia-audio", any(feature = "dimension-2d", feature = "dimension-3d")))]
    register_owned(&mut registry, &mut owners, &["acacia-audio"], |registry| {
        #[cfg(feature = "dimension-3d")]
        {
            acacia_audio::register_audio_source_3d_descriptor(registry);
            acacia_audio::register_audio_listener_3d_descriptor(registry);
        }
        #[cfg(feature = "dimension-2d")]
        {
            acacia_audio::register_audio_source_2d_descriptor(registry);
            acacia_audio::register_audio_listener_2d_descriptor(registry);
        }
        acacia_audio::spatial::rooms::descriptors::register_audio_room_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_portal_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_surface_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_multi_position_emitter_descriptor(registry);
    });

    #[cfg(feature = "acacia-animation3d")]
    register_owned(&mut registry, &mut owners, &["acacia-animation3d"], |registry| {
        acacia_animation3d::node_descriptors::register_animation_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-navigation2d")]
    register_owned(&mut registry, &mut owners, &["acacia-navigation2d"], |registry| {
        acacia_navigation2d::register_navigation_2d_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-navigation3d")]
    register_owned(&mut registry, &mut owners, &["acacia-navigation3d"], |registry| {
        acacia_navigation3d::register_navigation_3d_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-terrain2d")]
    register_owned(&mut registry, &mut owners, &["acacia-terrain2d"], |registry| {
        acacia_terrain2d::register_terrain_2d_descriptor(registry);
    });

    #[cfg(feature = "acacia-terrain3d")]
    register_owned(&mut registry, &mut owners, &["acacia-terrain3d"], |registry| {
        acacia_terrain::register_terrain_descriptor(registry);
    });

    #[cfg(feature = "acacia-physics3d")]
    register_owned(&mut registry, &mut owners, &["acacia-physics3d"], |registry| {
        acacia_physics3d::register_collider_descriptor_3d(registry);
        acacia_physics3d::register_rigidbody_descriptor_3d(registry);
        acacia_physics3d::register_character_controller_descriptor_3d(registry);
        acacia_physics3d::register_joint_descriptor_3d(registry);
    });

    #[cfg(feature = "acacia-physics2d")]
    register_owned(&mut registry, &mut owners, &["acacia-physics2d"], |registry| {
        acacia_physics2d::register_rigidbody_descriptor_2d(registry);
        acacia_physics2d::register_character_controller_descriptor_2d(registry);
        acacia_physics2d::register_joint_descriptor_2d(registry);
        acacia_physics2d::register_collider_descriptor_2d(registry);
    });

    #[cfg(feature = "acacia-cloth")]
    register_owned(&mut registry, &mut owners, &["acacia-cloth"], |registry| {
        acacia_cloth::register_cloth_descriptor(registry);
    });

    #[cfg(feature = "acacia-environment3d")]
    register_owned(&mut registry, &mut owners, &["acacia-environment3d"], |registry| {
        acacia_environment::register_atmosphere_descriptor(registry);
        acacia_environment::register_sky_cubemap_descriptor(registry);
        acacia_environment::register_clouds_descriptor(registry);
        acacia_environment::register_fog_descriptor(registry);
    });

    // The 2D lights ship in their own package, not acacia-rendering2d.
    #[cfg(feature = "acacia-lighting2d")]
    register_owned(&mut registry, &mut owners, &["acacia-lighting2d"], |registry| {
        acacia_light2d::node_descriptors::register_ambient_light_descriptor(registry);
        acacia_light2d::node_descriptors::register_directional_light_2d_descriptor(registry);
        acacia_light2d::node_descriptors::register_point_light_2d_descriptor(registry);
        acacia_light2d::node_descriptors::register_spot_light_2d_descriptor(registry);
        acacia_light2d::node_descriptors::register_shadow_caster_descriptor(registry);
    });

    // The vfx crate exposes a combined `register_emitter_descriptors`, but the
    // two dimensions live in distinct packages, so they register separately
    // here (each registers its CPU and GPU particle system).
    #[cfg(feature = "acacia-particles3d")]
    register_owned(&mut registry, &mut owners, &["acacia-particles3d"], |registry| {
        acacia_particles3d::engine::register_particle_system_3d_descriptors(registry);
    });

    #[cfg(feature = "acacia-particles2d")]
    register_owned(&mut registry, &mut owners, &["acacia-particles2d"], |registry| {
        acacia_particles2d::engine::register_particle_system_2d_descriptors(registry);
    });

    #[cfg(feature = "acacia-water")]
    register_owned(&mut registry, &mut owners, &["acacia-water"], |registry| {
        acacia_water::register_water_surface_descriptor(registry);
        acacia_water::register_buoyancy_descriptor(registry);
    });

    // Zones are core to every game: the runtime registers Zone2D exactly
    // when it is built with 2D and Zone3D when it is built with 3D, which
    // these packages enable.
    register_owned(&mut registry, &mut owners, PACKAGES_2D, |registry| {
        acacia_zone::engine::register_zone_2d_descriptor(registry);
    });

    register_owned(&mut registry, &mut owners, PACKAGES_3D, |registry| {
        acacia_zone::engine::register_zone_3d_descriptor(registry);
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

fn role_scope(role: RuntimeRole) -> RoleScope {
    match role {
        RuntimeRole::Client => RoleScope::Client,
        RuntimeRole::Server => RoleScope::Server,
    }
}

/// Why a project that enables none of the engine packages `owners` cannot use
/// a component of theirs.
fn disabled_reason(owners: &[&str]) -> String {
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
    format!("requires {requirement}; add it to [engine.packages] enabled in the project manifest")
}

impl AuthoringComponents {
    /// The descriptors of every compiled engine package.
    pub fn registry(&self) -> &NodeComponentRegistry {
        &self.registry
    }

    /// Report every canonical component whose owning engine package(s) are all
    /// disabled. Runs after canonicalization, so keys are descriptor ids. Keys
    /// with no owners entry (script/native-plugin components) pass through:
    /// the packer validates those elsewhere.
    pub fn validate_enabled_packages(&self, node_file: &NodeFile, is_enabled: impl Fn(&str) -> bool) -> Vec<String> {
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
                issues.push(format!(
                    "component '{component}' on node '{}' {}",
                    node.name,
                    disabled_reason(owners)
                ));
            }
        }
        issues
    }

    /// The components a game of `role` that runs from authored files does not
    /// load, for its [`NodeLoadPolicy`](acacia_node::NodeLoadPolicy).
    ///
    /// A component is refused, in the words of
    /// [`validate_enabled_packages`](Self::validate_enabled_packages), when
    /// `is_enabled` refuses every engine package that owns it. Any other that
    /// is [outside `role`](Self::outside_role) is left out.
    pub fn unloaded_components(
        &self,
        role: RuntimeRole,
        is_enabled: impl Fn(&str) -> bool,
        keeps: impl Fn(&str) -> bool,
    ) -> Vec<UnloadedComponent> {
        let role = role_scope(role);
        self.registry
            .descriptors()
            .filter_map(|registration| {
                if let Some(owners) = self.owners.get(&registration.descriptor.id)
                    && !owners.iter().any(|owner| is_enabled(owner))
                {
                    return Some(UnloadedComponent::refused(registration, disabled_reason(owners)));
                }
                self.component_outside(registration, role, &keeps)
                    .map(|_| UnloadedComponent::left_out(registration))
            })
            .collect()
    }

    /// What of `node_file`, whose component keys are descriptor ids, does not
    /// belong in a game of `role`.
    ///
    /// The nodes are those [`nodes_outside_role`] finds, with its issues. A
    /// component is outside when its descriptor's role is the other one, or
    /// when `keeps` refuses every engine package that owns it; script and
    /// native-plugin components have no owner here and are never outside.
    pub fn outside_role(&self, node_file: &NodeFile, role: RuntimeRole, keeps: impl Fn(&str) -> bool) -> OutsideRole {
        let role = role_scope(role);
        let nodes = nodes_outside_role(node_file, role);
        let mut outside = OutsideRole {
            nodes: nodes.nodes,
            components: HashMap::new(),
            issues: nodes.issues,
        };
        for node in &node_file.nodes {
            if outside.nodes.contains_key(&node.id) {
                continue;
            }
            for key in node.components.keys() {
                if let Some(registration) = self.registration(key)
                    && let Some(component) = self.component_outside(registration, role, &keeps)
                {
                    outside
                        .components
                        .entry(node.id)
                        .or_default()
                        .insert(key.clone(), component);
                }
            }
        }
        outside
    }

    fn component_outside(
        &self,
        registration: &NodeComponentDescriptor,
        role: RoleScope,
        keeps: impl Fn(&str) -> bool,
    ) -> Option<OutsideComponent> {
        let name = registration.name;
        if !registration.component_descriptor.role.includes(role) {
            return Some(OutsideComponent { name, packages: None });
        }
        let owners = *self.owners.get(&registration.descriptor.id)?;
        (!owners.iter().any(|owner| keeps(owner))).then_some(OutsideComponent {
            name,
            packages: Some(owners),
        })
    }

    /// The registration of the component stored under `key`, a descriptor id.
    fn registration(&self, key: &str) -> Option<&NodeComponentDescriptor> {
        self.registry.get_by_descriptor_id(key.parse().ok()?)
    }

    /// Leave out of `node_file` what is [outside `role`](Self::outside_role).
    /// Returns the names of what was removed: the nodes in file order, then
    /// the components, once each, in sorted order. When it returns none, the
    /// file is as it was.
    ///
    /// A remaining component keeps no reference to a removed node
    /// ([`remove_nodes`]).
    ///
    /// Fails, for either role and with the file as it was, with the message
    /// of each issue there is.
    pub fn filter_for_role(
        &self,
        node_file: &mut NodeFile,
        role: RuntimeRole,
        keeps: impl Fn(&str) -> bool,
    ) -> Result<Vec<String>, Vec<String>> {
        let outside = self.outside_role(node_file, role, keeps);
        if !outside.issues.is_empty() {
            return Err(outside.issues.into_iter().map(|issue| issue.message).collect());
        }
        let mut removed = remove_nodes(node_file, &outside.nodes, &self.registry);

        let mut stripped = BTreeSet::new();
        for node in &mut node_file.nodes {
            let Some(components) = outside.components.get(&node.id) else {
                continue;
            };
            node.components.retain(|key, _| match components.get(key) {
                Some(component) => {
                    stripped.insert(component.name.to_owned());
                    false
                }
                None => true,
            });
        }
        removed.extend(stripped);
        Ok(removed)
    }
}

#[cfg(test)]
#[path = "tests/authoring_registry/mod.rs"]
mod tests;
