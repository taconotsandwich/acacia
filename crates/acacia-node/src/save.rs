use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use acacia_core::Entity;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::Name;
use acacia_ecs::transform2d::LocalTransform2D;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::World;
#[cfg(feature = "scripting")]
use acacia_scripting_core::field_map::{blob_to_toml, dynamic_binary_to_toml, FieldMapResource};
#[cfg(feature = "scripting")]
use acacia_scripting_core::script_type_map::ScriptTypeMap;
#[cfg(feature = "scripting")]
use acacia_scripting_core::DynamicScriptFields;
#[cfg(feature = "scripting")]
use acacia_scripting_core::{PendingScriptFieldOrigin, PendingScriptFields};
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{
    component_storage_key, encode_component_payload, NodeData, NodeFile, NodeHeader, NodeSettings,
    Transform2DData, Transform3DData,
};
use crate::instance::NodeInstance;
use crate::plugin::{node_dimension, NodeDimension};
use crate::registry::NodeComponentRegistry;

/// The node-file `format_version` the serializer emits. v1 is the strict
/// authored format: every node carries an explicit `dimension` key and at most
/// one transform table.
const SAVE_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RootCountPolicy {
    ExactlyOne,
    OneOrMore,
}

/// Serialize a set of World entities into a `NodeFile`.
pub fn save_node(
    world: &World,
    registry: &NodeComponentRegistry,
    node_id: Uuid,
    node_name: &str,
    entities: &[Entity],
) -> Result<NodeFile, NodeError> {
    save_node_with_root_policy(
        world,
        registry,
        node_id,
        node_name,
        entities,
        RootCountPolicy::ExactlyOne,
    )
}

pub(crate) fn save_node_with_root_policy(
    world: &World,
    registry: &NodeComponentRegistry,
    node_id: Uuid,
    node_name: &str,
    entities: &[Entity],
    root_policy: RootCountPolicy,
) -> Result<NodeFile, NodeError> {
    let header = NodeHeader {
        id: node_id,
        name: node_name.to_string(),
        format_version: SAVE_FORMAT_VERSION,
        settings: NodeSettings::default(),
    };

    let entity_set: HashSet<Entity> = entities.iter().copied().collect();
    let root_count = count_roots(world, entities, &entity_set);
    let valid_root_count = match root_policy {
        RootCountPolicy::ExactlyOne => root_count == 1,
        RootCountPolicy::OneOrMore => root_count >= 1,
    };
    if !valid_root_count {
        return Err(NodeError::InvalidRootCount(root_count));
    }

    let mut nodes = Vec::with_capacity(entities.len());

    for &entity in entities {
        let uuid = world
            .get_entity_id(entity)
            .ok_or_else(|| missing_entity_uuid_error(entity))?;

        let name = world
            .get_component::<Name>(entity)
            .map(|n| n.0.clone())
            .unwrap_or_else(|| format!("Entity_{}", uuid.as_simple()));

        // The `NodeDimension` marker is authoritative: it -- not transform-
        // component presence -- decides the node's kind, the `dimension` key
        // written below, and which single transform table (if any) is emitted.
        // A general node emits no transform table, a 2D node only `transform_2d`,
        // a 3D node only `transform_3d` (even at identity). Refuse to serialize an
        // entity whose marker and component set disagree.
        let lt2d = world.get_component::<LocalTransform2D>(entity).copied();
        let lt3d = world.get_component::<LocalTransform3D>(entity).copied();
        let dimension = node_dimension(world, entity)
            .ok_or_else(|| missing_dimension_marker_error(uuid, &name))?;
        let (transform_3d_data, transform_2d_data) = match dimension {
            NodeDimension::General => {
                if lt3d.is_some() || lt2d.is_some() {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked General but carries a transform component",
                    ));
                }
                (None, None)
            }
            NodeDimension::D2 => match (lt2d, lt3d) {
                (Some(lt2), None) => (
                    None,
                    Some(Transform2DData {
                        position: [lt2.position.x, lt2.position.y],
                        rotation: lt2.rotation,
                        scale: [lt2.scale.x, lt2.scale.y],
                    }),
                ),
                (None, _) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 2D but has no LocalTransform2D component",
                    ))
                }
                (Some(_), Some(_)) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 2D but also carries a LocalTransform3D component",
                    ))
                }
            },
            NodeDimension::D3 => match (lt3d, lt2d) {
                (Some(lt), None) => (
                    Some(Transform3DData {
                        position: [lt.position.x, lt.position.y, lt.position.z],
                        rotation: [lt.rotation.x, lt.rotation.y, lt.rotation.z, lt.rotation.w],
                        scale: [lt.scale.x, lt.scale.y, lt.scale.z],
                    }),
                    None,
                ),
                (None, _) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 3D but has no LocalTransform3D component",
                    ))
                }
                (Some(_), Some(_)) => {
                    return Err(marker_component_mismatch(
                        uuid,
                        &name,
                        "is marked 3D but also carries a LocalTransform2D component",
                    ))
                }
            },
        };

        let parent_uuid = match world
            .get_component::<Parent>(entity)
            .filter(|p| entity_set.contains(&p.0))
        {
            Some(parent) => Some(
                world
                    .get_entity_id(parent.0)
                    .ok_or_else(|| missing_parent_uuid_error(entity, parent.0))?,
            ),
            None => None,
        };

        let order = derive_sibling_order(world, entity);

        let mut components = toml::Table::new();
        for descriptor in registry.descriptors() {
            // LocalTransform3D / LocalTransform2D are stored in the dedicated
            // `transform_3d` / `transform_2d` fields. Global transforms are
            // derived at runtime and should not be persisted.
            if matches!(
                descriptor.name,
                "LocalTransform3D" | "GlobalTransform3D" | "LocalTransform2D" | "GlobalTransform2D"
            ) {
                continue;
            }
            if let Some(value) = (descriptor.serialize_fn)(world, entity) {
                let payload = encode_component_payload(&descriptor.component_descriptor, value)
                    .map_err(|message| NodeError::ComponentDeserialize {
                        component: descriptor.name.to_string(),
                        message,
                    })?;
                components.insert(component_storage_key(descriptor.descriptor.id), payload);
            }
        }

        #[cfg(feature = "scripting")]
        let scripts = collect_script_tables(world, entity);
        // Without the `scripting` feature no managed-script state can exist in
        // the world (the staging component types are not even linked), so the
        // serialized `scripts` table is exactly empty.
        #[cfg(not(feature = "scripting"))]
        let scripts = toml::Table::new();

        // Persist node instance data if the entity is a node instance root.
        let instance = if let Some(inst) = world.get_component::<NodeInstance>(entity) {
            Some(inst.source_path.clone())
        } else {
            None
        };

        nodes.push(NodeData {
            id: uuid,
            name,
            order,
            parent: parent_uuid,
            // Authoritative dimension key, taken from the marker. Emitted on
            // every node in strict v1 files.
            dimension: Some(dimension.as_serialized_key().to_string()),
            transform_3d: transform_3d_data,
            transform_2d: transform_2d_data,
            components,
            scripts,
            instance,
            overrides: None,
        });
    }

    // Sort nodes in canonical BFS order (roots first, then children, then
    // grandchildren, siblings ordered by `order` field) so that save -> load
    // -> save produces identical TOML.
    let nodes = topological_sort_nodes(nodes);

    Ok(NodeFile { header, nodes })
}

#[cfg(feature = "scripting")]
pub(crate) fn collect_script_tables(world: &World, entity: Entity) -> toml::Table {
    let mut scripts = toml::Table::new();

    if let Some(stm) = world.get_resource::<ScriptTypeMap>() {
        let field_map = world.get_resource::<FieldMapResource>();

        for (script_component_id, script_type_id) in stm.iter_script_components() {
            if !world.has_component_by_id(entity, *script_component_id) {
                continue;
            }

            let Some(script_name) = stm.type_name(*script_type_id) else {
                continue;
            };

            let mut fields = toml::Table::new();
            if let Some(field_map) = field_map {
                if let (Some(blob_component_id), Some(entry)) = (
                    stm.field_blob_component_id(*script_type_id),
                    field_map.get_by_id(script_type_id.0),
                ) {
                    let blob_size = stm.field_blob_size(*script_type_id);
                    let mut blob = vec![0u8; blob_size];
                    let copied = unsafe {
                        world.get_component_bytes_by_id(
                            entity,
                            blob_component_id,
                            blob.as_mut_ptr(),
                            blob.len(),
                        )
                    };
                    if copied.is_some() {
                        fields = blob_to_toml(&blob, &entry.fields);
                    }
                }

                if let (Some(dynamic), Some(entry)) = (
                    world.get_component::<DynamicScriptFields>(entity),
                    field_map.get_by_id(script_type_id.0),
                ) {
                    for field in &entry.dynamic_fields {
                        let Some(value) = dynamic.get(script_type_id.0, &field.name) else {
                            continue;
                        };

                        let toml_value = dynamic_binary_to_toml(&value.bytes, field);

                        if let Some(toml_value) = toml_value {
                            fields.insert(field.name.clone(), toml_value);
                        }
                    }
                }
            }

            scripts.insert(script_name.to_string(), toml::Value::Table(fields));
        }
    }

    if let Some(pending) = world.get_component::<PendingScriptFields>(entity) {
        for (script_name, blob) in &pending.scripts {
            if scripts.contains_key(script_name) {
                continue;
            }
            if pending.origin(script_name) == Some(PendingScriptFieldOrigin::MaterializedBlob) {
                let Some(entry) = world
                    .get_resource::<FieldMapResource>()
                    .and_then(|field_map| field_map.get_by_name(script_name))
                else {
                    continue;
                };
                if blob.len() != entry.blob_size as usize {
                    continue;
                }
                let mut fields = blob_to_toml(blob, &entry.fields);
                if let Some(dynamic) = world.get_component::<DynamicScriptFields>(entity) {
                    for field in &entry.dynamic_fields {
                        let Some(value) = dynamic.get(entry.type_id, &field.name) else {
                            continue;
                        };
                        if let Some(value) = dynamic_binary_to_toml(&value.bytes, field) {
                            fields.insert(field.name.clone(), value);
                        }
                    }
                }
                scripts.insert(script_name.clone(), toml::Value::Table(fields));
                continue;
            }
            let toml_str = String::from_utf8_lossy(blob);
            if let Ok(table) = toml::from_str::<toml::Value>(&toml_str) {
                scripts.insert(script_name.clone(), table);
            }
        }
    }

    scripts
}

/// Sort nodes in BFS order: roots first, then their children, etc.
/// Siblings are ordered by the `order` field.
fn topological_sort_nodes(mut nodes: Vec<NodeData>) -> Vec<NodeData> {
    let uuid_set: std::collections::HashSet<Uuid> = nodes.iter().map(|n| n.id).collect();
    let mut children_map: HashMap<Uuid, Vec<usize>> = HashMap::new();
    let mut root_indices: Vec<usize> = Vec::new();

    for (i, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent_uuid) if uuid_set.contains(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(i);
            }
            _ => {
                root_indices.push(i);
            }
        }
    }

    // Sort roots and children groups by order field.
    root_indices.sort_by_key(|&i| nodes[i].order);
    for children in children_map.values_mut() {
        children.sort_by_key(|&i| nodes[i].order);
    }

    // BFS traversal.
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    let mut queue = std::collections::VecDeque::new();
    for &i in &root_indices {
        queue.push_back(i);
    }
    while let Some(i) = queue.pop_front() {
        order.push(i);
        if let Some(children) = children_map.get(&nodes[i].id) {
            for &ci in children {
                queue.push_back(ci);
            }
        }
    }

    // Reorder nodes by the BFS ordering. Handle any nodes not reached by BFS
    // (shouldn't happen, but be safe).
    let mut visited = vec![false; nodes.len()];
    let mut result = Vec::with_capacity(nodes.len());
    for &i in &order {
        visited[i] = true;
    }

    // We need to extract nodes by index without borrowing issues.
    // Replace nodes with dummies and collect in order.
    let mut indexed: Vec<Option<NodeData>> = nodes.drain(..).map(Some).collect();
    for &i in &order {
        if let Some(node) = indexed[i].take() {
            result.push(node);
        }
    }
    // Append any unvisited nodes (safety net).
    for node in indexed.into_iter().flatten() {
        result.push(node);
    }

    result
}

fn count_roots(world: &World, entities: &[Entity], entity_set: &HashSet<Entity>) -> usize {
    entities
        .iter()
        .filter(|&&entity| {
            world
                .get_component::<Parent>(entity)
                .is_none_or(|parent| !entity_set.contains(&parent.0))
        })
        .count()
}

fn missing_entity_uuid_error(entity: Entity) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "EntityId".to_string(),
        message: format!("entity {entity:?} must have a UUID assigned before saving"),
    }
}

/// The entity carries no authoritative `NodeDimension` marker, so its kind is
/// unknown and it cannot be serialized.
fn missing_dimension_marker_error(uuid: Uuid, name: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: "has no NodeDimension marker (every node must be marked General, 2D, or 3D)"
            .to_string(),
    }
}

/// The entity's authoritative `NodeDimension` marker disagrees with its
/// transform component set; `detail` names the specific contradiction.
fn marker_component_mismatch(uuid: Uuid, name: &str, detail: &str) -> NodeError {
    NodeError::MarkerComponentMismatch {
        node: uuid,
        name: name.to_string(),
        detail: detail.to_string(),
    }
}

fn missing_parent_uuid_error(entity: Entity, parent: Entity) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "Parent".to_string(),
        message: format!(
            "entity {entity:?} has included parent {parent:?} without a UUID assigned"
        ),
    }
}

/// Derive sibling order from position in parent's Children list.
fn derive_sibling_order(world: &World, entity: Entity) -> i32 {
    let parent = match world.get_component::<Parent>(entity) {
        Some(p) => p.0,
        None => return 0,
    };

    let children = match world.get_component::<Children>(parent) {
        Some(c) => &c.0,
        None => return 0,
    };

    children
        .iter()
        .position(|&e| e == entity)
        .map(|i| (i as i32) * 10)
        .unwrap_or(0)
}

/// Serialize a `NodeFile` to a TOML string.
///
/// Float values are cleaned up to avoid f32 precision noise in the output
/// (e.g. `0.3` instead of `0.30000001192092896`).
pub fn to_toml_string(tree: &NodeFile) -> Result<String, NodeError> {
    let s = toml::to_string_pretty(tree)?;
    Ok(clean_f32_floats_in_toml(&s))
}

/// Replace f64 float literals in a TOML string that look like imprecise f32
/// representations with their clean minimal form.  Operates on the serialized
/// text so the original section ordering is preserved.
fn clean_f32_floats_in_toml(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    let mut string_delimiter = 0u8;
    let mut triple_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        if in_string {
            result.push(bytes[i] as char);

            if string_delimiter == b'"' && !triple_string {
                if escaped {
                    escaped = false;
                } else if bytes[i] == b'\\' {
                    escaped = true;
                } else if bytes[i] == b'"' {
                    in_string = false;
                }
                i += 1;
                continue;
            }

            if triple_string {
                if i + 2 < bytes.len()
                    && bytes[i] == string_delimiter
                    && bytes[i + 1] == string_delimiter
                    && bytes[i + 2] == string_delimiter
                {
                    result.push(bytes[i + 1] as char);
                    result.push(bytes[i + 2] as char);
                    i += 3;
                    in_string = false;
                    triple_string = false;
                    continue;
                }
            } else if bytes[i] == string_delimiter {
                in_string = false;
            }

            i += 1;
            continue;
        }

        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_string = true;
            string_delimiter = bytes[i];
            triple_string =
                i + 2 < bytes.len() && bytes[i + 1] == bytes[i] && bytes[i + 2] == bytes[i];
            if triple_string {
                result.push(bytes[i] as char);
                result.push(bytes[i + 1] as char);
                result.push(bytes[i + 2] as char);
                i += 3;
            } else {
                result.push(bytes[i] as char);
                i += 1;
            }
            escaped = false;
            continue;
        }

        // Look for the start of a float literal: optional minus, then digit.
        let start = i;
        let mut j = i;

        // Optional leading minus.
        if j < bytes.len() && bytes[j] == b'-' {
            j += 1;
        }

        // Need at least one digit, a dot, and digits after the dot.
        let digit_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == digit_start || j >= bytes.len() || bytes[j] != b'.' {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }
        j += 1; // skip dot
        let frac_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        let frac_digits = j - frac_start;

        // Only clean floats with 8+ fractional digits (f32->f64 noise signal).
        if frac_digits < 8 {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }

        // Make sure the preceding char isn't a letter/underscore (not a float).
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            result.push(bytes[i] as char);
            i += 1;
            continue;
        }

        let token = &input[start..j];
        if let Ok(f) = token.parse::<f64>() {
            let as_f32 = f as f32;
            if (as_f32 as f64 - f).abs() <= f64::EPSILON * f.abs().max(1.0) {
                result.push_str(&format!("{as_f32}"));
                i = j;
                continue;
            }
        }
        result.push(bytes[i] as char);
        i += 1;
    }

    result
}

/// Write a node file atomically (temp file + rename).
pub fn write_node_file(path: &Path, tree: &NodeFile) -> Result<(), NodeError> {
    let content = to_toml_string(tree)?;
    let temp_path = path.with_extension("acacia.tmp");
    fs::write(&temp_path, &content)?;
    fs::rename(&temp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::NodeComponentRegistry;
    use acacia_api_desc::{FieldDescriptor, FieldType};
    #[cfg(feature = "scripting")]
    use acacia_core::ComponentTypeId;
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform2d::LocalTransform2D;
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_ecs::World;
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::field_map::{
        DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry, DYNAMIC_TAG_STRING,
    };
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
    #[cfg(feature = "scripting")]
    use acacia_scripting_core::DynamicFieldValue;
    use glam::{Quat, Vec2, Vec3};
    use serde::{Deserialize, Serialize};
    #[cfg(feature = "scripting")]
    use std::alloc::Layout;
    use uuid::Uuid;

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct Speed {
        value: f32,
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<NodeDimension>("NodeDimension");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<Speed>("Speed");
        world
    }

    /// Spawn a 3D node: stamps the authoritative `NodeDimension::D3` marker and
    /// the matching `LocalTransform3D`, mirroring `create_node` for tests that
    /// need a specific transform.
    fn spawn_3d(world: &mut World, transform: LocalTransform3D) -> Entity {
        let entity = world.spawn();
        world.add_component(entity, NodeDimension::D3);
        world.add_component(entity, transform);
        entity
    }

    #[test]
    fn save_simple_hierarchy() {
        let mut world = setup_world();
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<Speed>(
            "Speed",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );
        let speed_component_key = registry
            .get_by_name("Speed")
            .unwrap()
            .descriptor
            .id
            .to_string();

        let parent = spawn_3d(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let parent_id = world.assign_id(parent);
        world.add_component(parent, Speed { value: 5.0 });

        let child = spawn_3d(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(4.0, 5.0, 6.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let child_id = world.assign_id(child);
        world.set_parent(child, parent);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(
            &world,
            &registry,
            node_file_id,
            "Test Tree",
            &[parent, child],
        )
        .unwrap();

        assert_eq!(tree.nodes.len(), 2);
        assert_eq!(tree.nodes[0].id, parent_id);
        assert_eq!(tree.nodes[1].id, child_id);
        assert_eq!(tree.nodes[1].parent, Some(parent_id));
        assert!(tree.nodes[0].components.contains_key(&speed_component_key));
    }

    #[test]
    fn save_rejects_empty_entity_set() {
        let world = setup_world();
        let registry = NodeComponentRegistry::new();

        let result = save_node(&world, &registry, Uuid::new_v4(), "Empty", &[]);

        assert!(matches!(result, Err(NodeError::InvalidRootCount(0))));
    }

    #[test]
    fn save_rejects_multiple_roots() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let root_a = world.spawn();
        world.assign_id(root_a);
        world.add_component(root_a, LocalTransform3D::default());

        let root_b = world.spawn();
        world.assign_id(root_b);
        world.add_component(root_b, LocalTransform3D::default());

        let result = save_node(
            &world,
            &registry,
            Uuid::new_v4(),
            "MultiRoot",
            &[root_a, root_b],
        );

        assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
    }

    /// A 3D-marked entity that also carries a `LocalTransform2D` component is a
    /// marker/component disagreement: save refuses it rather than guessing.
    #[test]
    fn save_rejects_entity_with_both_2d_and_3d_transforms() {
        let mut world = setup_world();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        let id = world.assign_id(entity);
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::ZERO,
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        let result = save_node(&world, &registry, Uuid::new_v4(), "Mixed", &[entity]);

        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    #[test]
    fn sibling_order_matches_children_list() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let parent = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(parent);

        let child_a = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(child_a);
        world.set_parent(child_a, parent);

        let child_b = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(child_b);
        world.set_parent(child_b, parent);

        let child_c = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(child_c);
        world.set_parent(child_c, parent);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(
            &world,
            &registry,
            node_file_id,
            "Order Test",
            &[parent, child_a, child_b, child_c],
        )
        .unwrap();

        assert_eq!(tree.nodes[1].order, 0);
        assert_eq!(tree.nodes[2].order, 10);
        assert_eq!(tree.nodes[3].order, 20);
    }

    #[test]
    fn save_produces_valid_toml() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(&world, &registry, node_file_id, "TOML Test", &[entity]).unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.header.name, "TOML Test");
        assert_eq!(parsed.header.format_version, 1);
        assert_eq!(parsed.nodes.len(), 1);
        assert_eq!(parsed.nodes[0].dimension.as_deref(), Some("3d"));
        assert!(parsed.nodes[0].transform_3d.is_some());
        assert!(parsed.nodes[0].transform_2d.is_none());
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_scripts_from_active_ecs_field_blob() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let script_type_id = ScriptTypeId(0xA11CE);
        let script_component_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            script_component_id,
            Layout::new::<u8>(),
            None,
            None,
            "ScriptSlot",
        );

        let blob_component_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            blob_component_id,
            Layout::from_size_align(4, 4).unwrap(),
            None,
            None,
            "ScriptFieldBlob",
        );

        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "EnemyAI".to_string(),
            CallbackMask::ALL,
            script_component_id,
        );
        script_types.register_field_blob(script_type_id, blob_component_id, 4, 4);
        world.insert_resource(script_types);

        world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
            type_id: script_type_id.0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "label".to_string(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        }]));

        let script_marker = 1u8;
        let speed = 2.5f32.to_le_bytes();
        let mut dynamic_fields = DynamicScriptFields::default();
        let mut label = Vec::new();
        label.extend_from_slice(&5i32.to_le_bytes());
        label.extend_from_slice(b"brute");
        dynamic_fields.set(
            script_type_id.0,
            "label".to_string(),
            DynamicFieldValue::binary(label),
        );
        unsafe {
            world
                .add_component_by_id(entity, script_component_id, &script_marker as *const u8, 1)
                .unwrap();
            world
                .add_component_by_id(entity, blob_component_id, speed.as_ptr(), speed.len())
                .unwrap();
        }
        world.register_component::<DynamicScriptFields>("DynamicScriptFields");
        world.add_component(entity, dynamic_fields);

        let tree = save_node(&world, &registry, Uuid::new_v4(), "ScriptBlob", &[entity]).unwrap();

        let script = tree.nodes[0]
            .scripts
            .get("EnemyAI")
            .and_then(toml::Value::as_table)
            .expect("active script blob should save as a script table");
        assert_eq!(
            script.get("speed").and_then(toml::Value::as_float),
            Some(2.5)
        );
        assert_eq!(
            script.get("label").and_then(toml::Value::as_str),
            Some("brute")
        );
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn save_materialized_clone_before_reattach_decodes_fixed_and_dynamic_fields() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let type_id = 0xC10E_u64;
        let mut field_map = FieldMapResource::from_entries(vec![FieldBlobEntry {
            type_id,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "label".to_string(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        }]);
        field_map.register_name("EnemyAI".to_string(), type_id);
        world.insert_resource(field_map);

        let mut pending = PendingScriptFields::default();
        pending.insert_materialized("EnemyAI".to_string(), 2.5f32.to_le_bytes().to_vec());
        PendingScriptFields::register(&mut world);
        world.add_component(entity, pending);

        let mut dynamic = DynamicScriptFields::default();
        let mut label = 5i32.to_le_bytes().to_vec();
        label.extend_from_slice(b"brute");
        dynamic.set(
            type_id,
            "label".to_string(),
            DynamicFieldValue::binary(label),
        );
        world.register_component::<DynamicScriptFields>("DynamicScriptFields");
        world.add_component(entity, dynamic);

        let tree = save_node(&world, &registry, Uuid::new_v4(), "Clone", &[entity]).unwrap();
        let script = tree.nodes[0].scripts["EnemyAI"].as_table().unwrap();
        assert_eq!(script["speed"].as_float(), Some(2.5));
        assert_eq!(script["label"].as_str(), Some("brute"));
    }

    #[test]
    fn float_cleanup_does_not_rewrite_strings() {
        let input = r#"
value = 0.30000001192092896
name = "0.30000001192092896"
literal = '0.30000001192092896'
multi = """
0.30000001192092896
"""
"#;

        let cleaned = clean_f32_floats_in_toml(input);

        assert!(cleaned.contains("value = 0.3"));
        assert!(cleaned.contains(r#"name = "0.30000001192092896""#));
        assert!(cleaned.contains("literal = '0.30000001192092896'"));
        assert!(cleaned.contains("0.30000001192092896\n\"\"\""));
    }

    #[test]
    fn save_missing_entity_uuid_returns_error() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::default());

        let result = save_node(&world, &registry, Uuid::new_v4(), "Missing UUID", &[entity]);

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, .. }) if component == "EntityId"
        ));
    }

    /// Verify that `write_node_file` leaves no `.acacia.tmp` remnant file
    /// after a successful write, and that the final file contains the expected
    /// TOML content.
    #[test]
    fn atomic_write_no_partial_file() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);

        let node_file_id = Uuid::new_v4();
        let tree = save_node(&world, &registry, node_file_id, "AtomicWrite", &[entity]).unwrap();

        let dir = std::env::temp_dir();
        let target = dir.join(format!("acacia_test_{}.acacia", node_file_id.as_simple()));
        let tmp = target.with_extension("acacia.tmp");

        write_node_file(&target, &tree).expect("write_node_file must succeed");

        // Temp file must not exist after the atomic rename.
        assert!(
            !tmp.exists(),
            "temporary file {tmp:?} must be removed after atomic write"
        );

        // The target file must exist and contain valid TOML.
        assert!(target.exists(), "target file {target:?} must exist");
        let content = fs::read_to_string(&target).expect("target file must be readable");
        let parsed: NodeFile =
            toml::from_str(&content).expect("target file content must be valid TOML");
        assert_eq!(parsed.header.name, "AtomicWrite");

        let _ = fs::remove_file(&target);
    }

    /// Save a node file to TOML and snapshot the first 512 bytes of its content as
    /// a hex string. This acts as a format regression guard: if the TOML header
    /// structure changes, the snapshot will catch it.
    ///
    /// Note: The header (format_version, node id, etc.) uses a fixed UUID
    /// so the snapshot is deterministic.
    #[test]
    fn binary_header_snapshot() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_specific_id(
            entity,
            Uuid::parse_str("aaaaaaaa-0000-0000-0000-000000000001").unwrap(),
        );

        let fixed_tree_id = Uuid::parse_str("bbbbbbbb-0000-0000-0000-000000000000").unwrap();
        let tree = save_node(
            &world,
            &registry,
            fixed_tree_id,
            "HeaderSnapshot",
            &[entity],
        )
        .unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        let bytes = toml_str.as_bytes();
        let header_bytes = &bytes[..bytes.len().min(512)];
        let hex_header: String = header_bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");

        insta::assert_snapshot!(hex_header);
    }

    /// Saving an entity with no dimension marker is refused: the kind is
    /// unknown, so the serializer cannot decide the `dimension` key or transform.
    #[test]
    fn save_rejects_entity_without_dimension_marker() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        // Spawn a transform-bearing entity WITHOUT a NodeDimension marker.
        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, LocalTransform3D::default());

        let result = save_node(&world, &registry, Uuid::new_v4(), "Unmarked", &[entity]);
        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    /// A General-marked entity that carries a transform component is refused.
    #[test]
    fn save_rejects_general_marker_with_transform() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, NodeDimension::General);
        world.add_component(entity, LocalTransform3D::default());

        let result = save_node(&world, &registry, Uuid::new_v4(), "BadGeneral", &[entity]);
        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    /// A 3D-marked entity missing its `LocalTransform3D` component is refused.
    #[test]
    fn save_rejects_3d_marker_without_transform() {
        let mut world = setup_world();
        let registry = NodeComponentRegistry::new();

        let entity = world.spawn();
        let id = world.assign_id(entity);
        world.add_component(entity, NodeDimension::D3);

        let result = save_node(&world, &registry, Uuid::new_v4(), "BadD3", &[entity]);
        assert!(
            matches!(result, Err(NodeError::MarkerComponentMismatch { node, .. }) if node == id),
            "expected MarkerComponentMismatch, got {result:?}"
        );
    }

    /// A General-marked entity (no transform) saves to a strict node file whose node
    /// carries `dimension = "general"` and neither transform table; loading it
    /// back stamps the General marker and attaches no transform component.
    #[test]
    fn save_general_node_round_trip() {
        let mut world = World::new();
        let registry = NodeComponentRegistry::new();

        let entity = crate::plugin::create_node(&mut world, NodeDimension::General);
        let entity_id = world.assign_id(entity);

        let tree = save_node(&world, &registry, Uuid::new_v4(), "GeneralFile", &[entity]).unwrap();
        assert_eq!(tree.header.format_version, 1);
        assert_eq!(tree.nodes[0].dimension.as_deref(), Some("general"));
        assert!(tree.nodes[0].transform_3d.is_none());
        assert!(tree.nodes[0].transform_2d.is_none());

        let toml_str = to_toml_string(&tree).unwrap();
        assert!(toml_str.contains("dimension = \"general\""));
        assert!(!toml_str.contains("[node.transform_3d]"));
        assert!(!toml_str.contains("[node.transform_2d]"));

        let mut reload = World::new();
        crate::plugin::register_node_runtime_components(&mut reload);
        crate::load::load_node(&mut reload, &registry, &toml_str).unwrap();
        let reloaded = reload.lookup_by_id(entity_id).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&reload, reloaded),
            Some(NodeDimension::General)
        );
        assert!(reload.get_component::<LocalTransform3D>(reloaded).is_none());
        assert!(reload.get_component::<LocalTransform2D>(reloaded).is_none());
    }

    /// A 3D node saves with `dimension = "3d"` and only a `[node.transform_3d]`
    /// table (even at identity); a 2D node saves with `dimension = "2d"` and only
    /// `[node.transform_2d]`. Each round-trips back to its marker and exactly its
    /// matching transform component. (2D and 3D cannot share a file under the
    /// strict edge rule, so they save to separate files.)
    #[test]
    fn save_dimensional_nodes_round_trip() {
        let registry = NodeComponentRegistry::new();

        // --- 3D node at identity ---
        let mut world_3d = World::new();
        let e3 = crate::plugin::create_node(&mut world_3d, NodeDimension::D3);
        let id3 = world_3d.assign_id(e3);
        let tree3 = save_node(&world_3d, &registry, Uuid::new_v4(), "ThreeFile", &[e3]).unwrap();
        assert_eq!(tree3.nodes[0].dimension.as_deref(), Some("3d"));
        assert!(tree3.nodes[0].transform_3d.is_some());
        assert!(tree3.nodes[0].transform_2d.is_none());
        let toml3 = to_toml_string(&tree3).unwrap();
        assert!(toml3.contains("dimension = \"3d\""));
        assert!(toml3.contains("[node.transform_3d]"));
        assert!(!toml3.contains("[node.transform_2d]"));

        let mut reload_3d = World::new();
        crate::plugin::register_node_runtime_components(&mut reload_3d);
        crate::load::load_node(&mut reload_3d, &registry, &toml3).unwrap();
        let r3 = reload_3d.lookup_by_id(id3).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&reload_3d, r3),
            Some(NodeDimension::D3)
        );
        assert!(reload_3d.get_component::<LocalTransform3D>(r3).is_some());
        assert!(reload_3d.get_component::<LocalTransform2D>(r3).is_none());

        // --- 2D node ---
        let mut world_2d = World::new();
        let e2 = crate::plugin::create_node(&mut world_2d, NodeDimension::D2);
        let id2 = world_2d.assign_id(e2);
        let tree2 = save_node(&world_2d, &registry, Uuid::new_v4(), "TwoFile", &[e2]).unwrap();
        assert_eq!(tree2.nodes[0].dimension.as_deref(), Some("2d"));
        assert!(tree2.nodes[0].transform_2d.is_some());
        assert!(tree2.nodes[0].transform_3d.is_none());
        let toml2 = to_toml_string(&tree2).unwrap();
        assert!(toml2.contains("dimension = \"2d\""));
        assert!(toml2.contains("[node.transform_2d]"));
        assert!(!toml2.contains("[node.transform_3d]"));

        let mut reload_2d = World::new();
        crate::plugin::register_node_runtime_components(&mut reload_2d);
        crate::load::load_node(&mut reload_2d, &registry, &toml2).unwrap();
        let r2 = reload_2d.lookup_by_id(id2).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&reload_2d, r2),
            Some(NodeDimension::D2)
        );
        assert!(reload_2d.get_component::<LocalTransform2D>(r2).is_some());
        assert!(reload_2d.get_component::<LocalTransform3D>(r2).is_none());
    }

    /// A strict file with an explicit `dimension` key loads and re-saves with
    /// the dimension preserved.
    #[test]
    fn strict_file_resaves_with_dimension() {
        let registry = NodeComponentRegistry::new();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "StrictFile"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "StrictRoot"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = World::new();
        crate::plugin::register_node_runtime_components(&mut world);
        crate::load::load_node(&mut world, &registry, toml).unwrap();
        let node_id = Uuid::parse_str("00000000-0000-0000-0000-0000000000bb").unwrap();
        let entity = world.lookup_by_id(node_id).unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&world, entity),
            Some(NodeDimension::D3)
        );

        let resaved =
            save_node(&world, &registry, Uuid::new_v4(), "StrictFile", &[entity]).unwrap();
        assert_eq!(resaved.header.format_version, 1);
        assert_eq!(resaved.nodes[0].dimension.as_deref(), Some("3d"));
        let resaved_toml = to_toml_string(&resaved).unwrap();
        assert!(resaved_toml.contains("format_version = 1"));
        assert!(resaved_toml.contains("dimension = \"3d\""));
    }
}
