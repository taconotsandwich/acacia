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

use acacia_api_desc::{ComponentDescriptor, DescriptorId, FieldId, FieldType, RoleScope};
use acacia_asset::RuntimeRole;
use acacia_binary::Value;
use acacia_node::file::{
    COMPONENT_FIELDS_FIELD, component_storage_key, decode_component_fields, try_decode_component_payload,
};
use acacia_node::{NodeComponent, NodeComponentDescriptor, NodeComponentRegistry, NodeData, NodeFile, NodeRole};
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
    /// Each node outside the role, with the node whose [`NodeRole`] puts it
    /// there: itself, or one above it.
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

/// A node whose role conflicts with the one it inherits, or does not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleIssue {
    pub node: Uuid,
    pub message: String,
}

/// Every package whose runtime turns on `dimension-2d`: a role running any of
/// them has the 2D core components (transforms, zones).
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
    // `RenderLayers`, `Tags`, `NodeRole`) and the dimension transform and
    // spline descriptors.
    for descriptor in registry.descriptors() {
        let packages: &'static [&'static str] = match descriptor.name {
            "Transform2D" | "WorldTransform2D" | "Spline2D" => PACKAGES_2D,
            "Transform3D" | "WorldTransform3D" | "Spline3D" => PACKAGES_3D,
            _ => &["acacia-core"],
        };
        owners.insert(descriptor.descriptor.id, packages);
    }

    #[cfg(feature = "acacia-rendering")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering"], |registry| {
        acacia_render::register_text_renderer_descriptor(registry);
        acacia_render::register_camera_render_overrides_descriptor(registry);
    });

    #[cfg(feature = "acacia-rendering3d")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering3d"], |registry| {
        acacia_render3d::camera_serde::register_camera_descriptor(registry);
        acacia_render3d::mesh_renderer_serde::register_mesh_renderer_descriptor(registry);
        acacia_render3d::mesh_filter_serde::register_mesh_filter_descriptor(registry);
        acacia_render3d::node_descriptors::register_skinned_mesh_renderer_descriptor(registry);
        acacia_render3d::node_descriptors::register_billboard_renderer_descriptor(registry);
        acacia_render3d::node_descriptors::register_decal_descriptor(registry);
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
        acacia_animation2d::node_descriptors::register_animator_2d_descriptor(registry);
    });

    #[cfg(feature = "acacia-tilemap")]
    register_owned(&mut registry, &mut owners, &["acacia-tilemap"], |registry| {
        acacia_tilemap::register_tilemap_2d_descriptor(registry);
        acacia_tilemap::register_tilemap_animator_descriptor(registry);
    });

    #[cfg(feature = "acacia-tilemap3d")]
    register_owned(&mut registry, &mut owners, &["acacia-tilemap3d"], |registry| {
        acacia_tilemap::tilemap3d::register_tilemap_3d_descriptor(registry);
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
        acacia_terrain::terrain2d::register_terrain_2d_descriptor(registry);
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
    });

    #[cfg(feature = "acacia-physics2d")]
    register_owned(&mut registry, &mut owners, &["acacia-physics2d"], |registry| {
        acacia_physics2d::register_rigidbody_descriptor_2d(registry);
        acacia_physics2d::register_character_controller_descriptor_2d(registry);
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

    /// What of `node_file`, whose component keys are descriptor ids, does not
    /// belong in a game of `role`.
    ///
    /// A node is outside, with its children, when the role it is in is the
    /// other one: its own [`NodeRole`], or else its parent's. A component is
    /// outside when its descriptor's role is the other one, or when `keeps`
    /// refuses every engine package that owns it; script and native-plugin
    /// components have no owner here and are never outside.
    ///
    /// A node whose role is the other than the one of a node above it is an
    /// issue, since no game would hold that node, and so is a role that does
    /// not decode. The answer then takes the role from the node above, and no
    /// role from one that does not decode.
    pub fn outside_role(&self, node_file: &NodeFile, role: RuntimeRole, keeps: impl Fn(&str) -> bool) -> OutsideRole {
        let role = match role {
            RuntimeRole::Client => RoleScope::Client,
            RuntimeRole::Server => RoleScope::Server,
        };
        let mut outside = nodes_outside(node_file, role);
        for node in &node_file.nodes {
            if outside.nodes.contains_key(&node.id) {
                continue;
            }
            for key in node.components.keys() {
                if let Some(component) = self.component_outside(key, role, &keeps) {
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

    fn component_outside(&self, key: &str, role: RoleScope, keeps: impl Fn(&str) -> bool) -> Option<OutsideComponent> {
        let registration = self.registration(key)?;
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
    /// A component field of a remaining node that names a removed node is
    /// emptied, and an entry of a component's list of node references that
    /// names one is dropped, which is what saving the component writes when
    /// its target was deleted. A script field keeps its id: it is looked up
    /// when a script uses it, and finds no node.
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
        let mut removed = Vec::new();
        node_file.nodes.retain(|node| {
            let stays = !outside.nodes.contains_key(&node.id);
            if !stays {
                removed.push(node.name.to_string());
            }
            stays
        });

        let mut stripped = BTreeSet::new();
        for node in &mut node_file.nodes {
            let components = outside.components.get(&node.id);
            node.components.retain(|key, payload| {
                if let Some(component) = components.and_then(|components| components.get(key)) {
                    stripped.insert(component.name.to_owned());
                    return false;
                }
                if let Some(registration) = self.registration(key) {
                    empty_references(&registration.component_descriptor, payload, &outside.nodes);
                }
                true
            });
        }
        removed.extend(stripped);
        Ok(removed)
    }
}

/// The nodes of `node_file` that are not in `role`, with an issue for each
/// node whose role conflicts with the one it inherits or does not decode.
fn nodes_outside(node_file: &NodeFile, role: RoleScope) -> OutsideRole {
    let mut children: HashMap<Option<Uuid>, Vec<&NodeData>> = HashMap::new();
    for node in &node_file.nodes {
        children.entry(node.parent).or_default().push(node);
    }

    let mut outside = OutsideRole::default();
    // Parents before children, each with the node above it that names the one
    // role it covers. Taking a node's children out of the map visits every
    // node once, whatever its parent says.
    let mut pending: Vec<(&NodeData, Option<(&NodeData, RoleScope)>)> = Vec::new();
    pending.extend(children.remove(&None).into_iter().flatten().map(|root| (root, None)));
    let mut next = 0;
    while let Some(&(node, inherited)) = pending.get(next) {
        next += 1;
        let own = node_role(node).unwrap_or_else(|message| {
            outside.issues.push(RoleIssue { node: node.id, message });
            RoleScope::Any
        });
        let named = match inherited {
            Some((above, scope)) => {
                if !own.includes(scope) {
                    outside.issues.push(RoleIssue {
                        node: node.id,
                        message: format!(
                            "node '{}' is only in the {}, but node '{}' above it is only in the {} with all its \
                             children, so no game would hold '{}'; give both one role, or move '{}' out",
                            node.name,
                            own.as_str(),
                            above.name,
                            scope.as_str(),
                            node.name,
                            node.name
                        ),
                    });
                }
                inherited
            }
            None => (own != RoleScope::Any).then_some((node, own)),
        };
        if let Some((names, scope)) = named
            && !scope.includes(role)
        {
            outside.nodes.insert(node.id, names.id);
        }
        pending.extend(
            children
                .remove(&Some(node.id))
                .into_iter()
                .flatten()
                .map(|child| (child, named)),
        );
    }
    outside
}

/// The role `node` names itself: `Any` without a [`NodeRole`].
fn node_role(node: &NodeData) -> Result<RoleScope, String> {
    let descriptor = NodeRole::component_descriptor();
    let key = component_storage_key(descriptor.id);
    let Some(payload) = node.components.get(&key) else {
        return Ok(RoleScope::Any);
    };
    let issue = |error: &dyn std::fmt::Display| format!("node '{}': {}: {error}", node.name, descriptor.name);
    let payload = try_decode_component_payload(&key, payload).map_err(|error| issue(&error))?;
    let fields = decode_component_fields(&descriptor, &payload.fields).map_err(|error| issue(&error))?;
    NodeRole::decode_component(&Value::Table(fields))
        .map(|component| component.role)
        .map_err(|error| issue(&error))
}

/// Empties every node reference in `payload`, a component described by
/// `descriptor`, that names a node in `removed`, and drops each entry of a
/// list of node references that does, as saving the list leaves out a
/// deleted target.
fn empty_references(descriptor: &ComponentDescriptor, payload: &mut Value, removed: &HashMap<Uuid, Uuid>) {
    let Some(fields) = payload
        .as_table_mut()
        .and_then(|table| table.get_mut(COMPONENT_FIELDS_FIELD))
        .and_then(Value::as_table_mut)
    else {
        return;
    };
    for field in &descriptor.fields {
        let id = FieldId::from_component_field(&descriptor.key, &field.name);
        let Some(stored) = fields.get_mut(&id.to_string()) else {
            continue;
        };
        match (&field.ty, stored) {
            (FieldType::EntityRef, Value::String(target)) => {
                if names_removed(target, removed) {
                    target.clear();
                }
            }
            (FieldType::Array { element }, Value::Array(targets)) if matches!(**element, FieldType::EntityRef) => {
                targets.retain(|target| !target.as_str().is_some_and(|target| names_removed(target, removed)));
            }
            _ => {}
        }
    }
}

/// Whether the stored node id `target` names a node in `removed`.
fn names_removed(target: &str, removed: &HashMap<Uuid, Uuid>) -> bool {
    Uuid::parse_str(target.trim()).is_ok_and(|target| removed.contains_key(&target))
}

#[cfg(test)]
#[path = "tests/authoring_registry/mod.rs"]
mod tests;
