use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

use acacia_api_desc::DescriptorKey;
use acacia_core::Entity;
use acacia_ecs::tags::Name;
use acacia_ecs::transform2d::LocalTransform2D;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::World;
use glam::{Quat, Vec2, Vec3};
use uuid::Uuid;

use acacia_ecs::PendingScriptFields;

use crate::error::NodeError;
use crate::file::{
    decode_component_fields, script_fields_without_metadata, script_table_enabled,
    try_decode_component_payload, DecodedComponentPayload, NodeData, NodeFile, Transform2DData,
    Transform3DData,
};
use crate::instance::{NodeInstance, NodeInstanceSource};
use crate::plugin::NodeDimension;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

const MIN_QUAT_LENGTH_SQUARED: f32 = 1.0e-12;

/// Extract the node UUID from a TOML string without fully parsing or loading it.
pub fn peek_node_id(toml_str: &str) -> Result<Uuid, NodeError> {
    let node_file = parse_node_file(toml_str)?;
    Ok(node_file.header.id)
}

/// Result of loading a node file into a World.
#[derive(Debug)]
pub struct NodeLoadResult {
    pub node_id: Uuid,
    pub node_name: String,
    pub root_entities: Vec<Entity>,
    pub all_entities: Vec<Entity>,
}

/// Result of instantiating a node with fresh runtime IDs while retaining source-node mapping.
#[derive(Debug)]
pub struct NodeInstantiationResult {
    pub load: NodeLoadResult,
    pub source_entities: HashMap<Uuid, Entity>,
}

fn spawned_entity(
    uuid_to_entity: &HashMap<Uuid, Entity>,
    node_id: Uuid,
) -> Result<Entity, NodeError> {
    uuid_to_entity
        .get(&node_id)
        .copied()
        .ok_or_else(|| NodeError::ComponentDeserialize {
            component: "NodeData".to_string(),
            message: format!("node {node_id} was not spawned before it was referenced"),
        })
}

fn despawn_entities(world: &mut World, entities: &[Entity]) {
    for &entity in entities.iter().rev() {
        world.despawn(entity);
    }
}

fn validate_sorted_node_count(sorted_count: usize, source_count: usize) -> Result<(), NodeError> {
    if sorted_count == source_count {
        Ok(())
    } else {
        Err(NodeError::CyclicInstance(
            "cyclic or unreachable hierarchy detected".to_string(),
        ))
    }
}

fn validate_unique_node_ids(nodes: &[NodeData]) -> Result<(), NodeError> {
    let mut seen_uuids: HashSet<Uuid> = HashSet::new();
    for node in nodes {
        if !seen_uuids.insert(node.id) {
            return Err(NodeError::DuplicateUuid(node.id));
        }
    }

    Ok(())
}

fn validate_parent_refs(nodes: &[NodeData]) -> Result<(), NodeError> {
    let node_ids: HashSet<Uuid> = nodes.iter().map(|node| node.id).collect();
    for node in nodes {
        if let Some(parent_uuid) = node.parent {
            if !node_ids.contains(&parent_uuid) {
                return Err(NodeError::MissingParent(parent_uuid));
            }
        }
    }

    Ok(())
}

fn transform_error(node_id: Uuid, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "LocalTransform3D".to_string(),
        message: format!("node {node_id}: {}", message.into()),
    }
}

fn validate_node_name(node_id: Uuid, name: &str) -> Result<(), NodeError> {
    if name.is_empty() {
        return Ok(());
    }
    if name == "." || name == ".." {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name cannot be '.' or '..'"),
        });
    }
    if name.chars().any(char::is_control) {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name cannot contain control characters"),
        });
    }
    const DISALLOWED_NAME_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    if name.chars().any(|c| DISALLOWED_NAME_CHARS.contains(&c)) {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name contains a reserved character"),
        });
    }
    if name.len() > 256 {
        return Err(NodeError::ComponentDeserialize {
            component: "Name".to_string(),
            message: format!("node {node_id}: name cannot exceed 256 characters"),
        });
    }
    Ok(())
}

fn validate_finite_array<const N: usize>(
    node_id: Uuid,
    field: &str,
    values: &[f32; N],
) -> Result<(), NodeError> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(transform_error(
                node_id,
                format!("{field}[{index}] must be finite, got {value}"),
            ));
        }
    }

    Ok(())
}

fn normalize_rotation(node_id: Uuid, rotation: [f32; 4]) -> Result<Quat, NodeError> {
    validate_finite_array(node_id, "rotation", &rotation)?;

    let quat = Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]);
    let length_squared = quat.length_squared();
    if length_squared <= MIN_QUAT_LENGTH_SQUARED {
        return Err(transform_error(
            node_id,
            "rotation quaternion must have non-zero length",
        ));
    }

    Ok(quat.normalize())
}

fn local_transform_from_data(
    node_id: Uuid,
    transform: &Transform3DData,
) -> Result<LocalTransform3D, NodeError> {
    validate_finite_array(node_id, "position", &transform.position)?;
    validate_finite_array(node_id, "scale", &transform.scale)?;

    Ok(LocalTransform3D {
        position: Vec3::new(
            transform.position[0],
            transform.position[1],
            transform.position[2],
        ),
        rotation: normalize_rotation(node_id, transform.rotation)?,
        scale: Vec3::new(transform.scale[0], transform.scale[1], transform.scale[2]),
    })
}

fn local_transform_2d_from_data(
    node_id: Uuid,
    transform: &Transform2DData,
) -> Result<LocalTransform2D, NodeError> {
    validate_finite_array(node_id, "position", &transform.position)?;
    validate_finite_array(node_id, "scale", &transform.scale)?;
    if !transform.rotation.is_finite() {
        return Err(transform_error(
            node_id,
            format!("rotation must be finite, got {}", transform.rotation),
        ));
    }
    Ok(LocalTransform2D {
        position: Vec2::new(transform.position[0], transform.position[1]),
        rotation: transform.rotation,
        scale: Vec2::new(transform.scale[0], transform.scale[1]),
    })
}

/// Pre-parse pass: walk the raw TOML for `[[node]]` entries that explicitly
/// declare both `[node.transform_3d]` and `[node.transform_2d]` (rejected as
/// [`NodeError::ConflictingTransforms`]). Runs before the typed parse so the
/// conflict-detection logic doesn't depend on serde resolution.
fn detect_transform_conflicts(toml_str: &str) -> Result<(), NodeError> {
    let raw: toml::Value = toml::from_str(toml_str)?;
    let Some(nodes_value) = raw.get("node") else {
        return Ok(());
    };
    let Some(nodes) = nodes_value.as_array() else {
        return Ok(());
    };
    for node in nodes {
        let Some(table) = node.as_table() else {
            continue;
        };
        let has_3d = table.contains_key("transform_3d");
        let has_2d = table.contains_key("transform_2d");
        if has_3d && has_2d {
            // Extract the id for the error so the user can locate the offender.
            let id_str = table.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let id = Uuid::parse_str(id_str).unwrap_or(Uuid::nil());
            return Err(NodeError::ConflictingTransforms(id));
        }
    }
    Ok(())
}

/// Parse a node TOML document with the same shape validation used by the
/// runtime loader.
pub fn parse_node_file(toml_str: &str) -> Result<NodeFile, NodeError> {
    detect_transform_conflicts(toml_str)?;
    Ok(toml::from_str(toml_str)?)
}

/// The highest `format_version` this build understands. Versions above this are
/// rejected loudly (a forward-compat file must not load silently mangled).
const MAX_FORMAT_VERSION: u32 = 1;

/// Walk the raw TOML and collect the node ids that explicitly author a
/// `[node.transform_3d]` table. The typed `NodeData::transform_3d` field always
/// deserializes (serde default = identity), so it cannot distinguish "absent"
/// from "explicit identity"; dimension/transform disagreement detection needs
/// the explicit-presence signal, which only the raw text carries. Mirrors the
/// approach of [`detect_transform_conflicts`].
fn explicit_transform_3d_ids(toml_str: &str) -> HashSet<Uuid> {
    let mut ids = HashSet::new();
    let Ok(raw) = toml::from_str::<toml::Value>(toml_str) else {
        return ids;
    };
    let Some(nodes) = raw.get("node").and_then(toml::Value::as_array) else {
        return ids;
    };
    for node in nodes {
        let Some(table) = node.as_table() else {
            continue;
        };
        if !table.contains_key("transform_3d") {
            continue;
        }
        if let Some(id) = table
            .get("id")
            .and_then(toml::Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
        {
            ids.insert(id);
        }
    }
    ids
}

/// Resolve every node's authoritative [`NodeDimension`] from a parsed file.
/// `format_version = 1` is the only accepted format. The per-node `dimension`
/// key is required and authoritative. A missing key, an unknown value, or a key
/// that disagrees with the node's transform tables is a parse error naming the
/// node. Versions above [`MAX_FORMAT_VERSION`] are rejected as unknown.
///
/// `explicit_3d` lists the node ids that authored an explicit
/// `[node.transform_3d]` table (from [`explicit_transform_3d_ids`] when the raw
/// text is available; empty otherwise). Runs before anything is spawned; the
/// existing both-transforms conflict is detected earlier by
/// [`detect_transform_conflicts`].
fn resolve_node_dimensions(
    node_file: &NodeFile,
    explicit_3d: &HashSet<Uuid>,
) -> Result<HashMap<Uuid, NodeDimension>, NodeError> {
    let version = node_file.header.format_version;
    if version > MAX_FORMAT_VERSION {
        return Err(NodeError::UnknownFormatVersion(version));
    }

    let mut dims = HashMap::with_capacity(node_file.nodes.len());
    for node in &node_file.nodes {
        let dimension = resolve_dimension(node, explicit_3d.contains(&node.id))?;
        dims.insert(node.id, dimension);
    }
    Ok(dims)
}

/// Resolve every node's authoritative dimension from an already-parsed
/// [`NodeFile`] (no raw TOML in hand). The explicit-`transform_3d` signal that
/// disagreement detection needs is reconstructed from the typed field:
/// serde only populates `transform_3d` when the source authored a
/// `[node.transform_3d]` table, so `Some` is exactly the explicit-present case.
/// Used by node_asset instance expansion to learn each node_asset node's kind for
/// override validation. Applies the same validation as [`resolve_node_dimensions`].
pub fn resolve_typed_node_dimensions(
    node_file: &NodeFile,
) -> Result<HashMap<Uuid, NodeDimension>, NodeError> {
    let explicit_3d: HashSet<Uuid> = node_file
        .nodes
        .iter()
        .filter(|n| n.transform_3d.is_some())
        .map(|n| n.id)
        .collect();
    resolve_node_dimensions(node_file, &explicit_3d)
}

/// Resolve the single reusable-asset root dimension without spawning entities.
///
/// This mirrors the validation that [`instantiate_node_file`] applies before it
/// returns a root entity, so callers can reject dimension-specific root
/// placement before mutating the world.
pub fn node_file_root_dimension(node_file: &NodeFile) -> Result<NodeDimension, NodeError> {
    validate_unique_node_ids(&node_file.nodes)?;
    validate_parent_refs(&node_file.nodes)?;
    let dims = resolve_typed_node_dimensions(node_file)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dims)?;

    let roots: Vec<&NodeData> = node_file
        .nodes
        .iter()
        .filter(|node| node.parent.is_none())
        .collect();
    if roots.len() != 1 {
        return Err(NodeError::InvalidRootCount(roots.len()));
    }

    Ok(dims[&roots[0].id])
}

/// Resolve a single node's dimension: the `dimension` key is required and
/// authoritative, and must agree with the node's transform tables.
/// `has_explicit_3d` is whether the raw TOML authored a `[node.transform_3d]`
/// table for this node.
/// Resolve a single node's dimension under the rules of the containing file's
/// `format_version`. Only version 1 is accepted. Used for added nodes embedded
/// in a structural override, whose containing version is the instance file's
/// version. The explicit-`transform_3d` signal is reconstructed from the typed
/// field, matching [`resolve_typed_node_dimensions`].
pub(crate) fn resolve_added_node_dimension(
    node: &NodeData,
    version: u32,
) -> Result<NodeDimension, NodeError> {
    if version > MAX_FORMAT_VERSION {
        return Err(NodeError::UnknownFormatVersion(version));
    }
    resolve_dimension(node, node.transform_3d.is_some())
}

fn resolve_dimension(node: &NodeData, has_explicit_3d: bool) -> Result<NodeDimension, NodeError> {
    let Some(raw) = node.dimension.as_deref() else {
        return Err(NodeError::MissingDimension(node.id));
    };
    let Some(dimension) = NodeDimension::from_serialized_key(raw) else {
        return Err(NodeError::UnknownDimension {
            node: node.id,
            value: raw.to_string(),
        });
    };

    // The marker is authoritative, but a file whose transform tables contradict
    // it is malformed and must fail loudly rather than silently honoring one
    // side. `detect_transform_conflicts` already rejected both-tables-present.
    let has_2d = node.transform_2d.is_some();
    let mismatch = |detail: &str| NodeError::DimensionTransformMismatch {
        node: node.id,
        dimension: raw.to_string(),
        detail: detail.to_string(),
    };
    match dimension {
        NodeDimension::General => {
            if has_2d {
                return Err(mismatch(
                    "carries a [node.transform_2d] table; a general node has no transform",
                ));
            }
            if has_explicit_3d {
                return Err(mismatch(
                    "carries a [node.transform_3d] table; a general node has no transform",
                ));
            }
        }
        NodeDimension::D2 => {
            if has_explicit_3d {
                return Err(mismatch("carries a [node.transform_3d] table"));
            }
        }
        NodeDimension::D3 => {
            if has_2d {
                return Err(mismatch("carries a [node.transform_2d] table"));
            }
        }
    }
    Ok(dimension)
}

/// Apply the strict v1 hierarchy rules using the resolved per-node dimensions:
///
/// - a 2D or 3D node's parent must be the same dimension, unless the node is a
///   file root (no parent);
/// - a general node's parent may be any kind;
/// - a general node's children must all be general.
///
/// All checks are direct parent/child edges; no ancestor walks. Runs after
/// `validate_parent_refs`, so every parent UUID resolves in `dims`.
fn validate_dimensional_hierarchy(
    nodes: &[NodeData],
    dims: &HashMap<Uuid, NodeDimension>,
) -> Result<(), NodeError> {
    for node in nodes {
        let Some(parent_uuid) = node.parent else {
            continue;
        };
        let child_d = dims[&node.id];
        let parent_d = dims[&parent_uuid];
        validate_dimension_edge(node.id, child_d, parent_uuid, parent_d)?;
    }
    Ok(())
}

/// Validate a single direct parent/child edge under the strict rules, returning
/// [`NodeError::InvalidDimensionEdge`] on violation. Shared by the file/asset
/// hierarchy pass and by node_asset instance expansion (added-node attachment).
pub(crate) fn validate_dimension_edge(
    child: Uuid,
    child_d: NodeDimension,
    parent: Uuid,
    parent_d: NodeDimension,
) -> Result<(), NodeError> {
    // The rule itself lives once, in `crate::plugin::validate_dimension_edge_kinds`;
    // this UUID-keyed wrapper adds the rich loader error.
    if crate::plugin::validate_dimension_edge_kinds(child_d, parent_d).is_err() {
        return Err(NodeError::InvalidDimensionEdge {
            child,
            child_kind: child_d.as_serialized_key().to_string(),
            parent,
            parent_kind: parent_d.as_serialized_key().to_string(),
        });
    }
    Ok(())
}

fn validate_root_transform_override(
    node_id: Uuid,
    transform: LocalTransform3D,
) -> Result<LocalTransform3D, NodeError> {
    let position = transform.position.to_array();
    let rotation = transform.rotation.to_array();
    let scale = transform.scale.to_array();

    validate_finite_array(node_id, "root_transform.position", &position)?;
    validate_finite_array(node_id, "root_transform.scale", &scale)?;

    Ok(LocalTransform3D {
        position: transform.position,
        rotation: normalize_rotation(node_id, rotation)?,
        scale: transform.scale,
    })
}

fn component_identity(_component_name: &str, payload: &DecodedComponentPayload) -> String {
    payload.descriptor_id.to_string()
}

fn resolve_component_for_payload<'a>(
    registry: &'a NodeComponentRegistry,
    component_name: &str,
    payload: &DecodedComponentPayload,
) -> Result<&'a NodeComponentDescriptor, NodeError> {
    if let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) {
        return Ok(descriptor);
    }
    Err(NodeError::UnknownComponent(component_identity(
        component_name,
        payload,
    )))
}

fn deserialize_node_components(
    world: &mut World,
    registry: &NodeComponentRegistry,
    entity: Entity,
    node: &NodeData,
) -> Result<(), NodeError> {
    for (component_name, value) in &node.components {
        // Friendly-name path: if the key matches a registered descriptor by
        // its `name` (e.g. `Camera2D`, `SpriteRenderer2D`), hand the value
        // straight to that descriptor's `deserialize_fn`. The deserialize_fn
        // expects friendly field keys (e.g. `Zoom`, `BackgroundR`) rather
        // than the stable UUID-keyed `fields` indirection. This is what
        // hand-authored `.acacia` worlds use.
        if let Some(descriptor) = registry.get_by_name(component_name) {
            (descriptor.deserialize_fn)(world, entity, value)?;
            continue;
        }

        if component_name
            .parse::<acacia_api_desc::DescriptorId>()
            .is_err()
        {
            if component_name.contains('.') {
                if let Ok(descriptor_key) = DescriptorKey::new(component_name.clone()) {
                    if let Some(descriptor) = registry.get_by_descriptor_key(&descriptor_key) {
                        (descriptor.deserialize_fn)(world, entity, value)?;
                        continue;
                    }
                }
            }

            return Err(NodeError::UnknownComponent(component_name.clone()));
        }

        // Stable descriptor-id path: the key must parse as a `DescriptorId`
        // UUID and the value must follow the `fields = { <field-id> = ... }`
        // schema. Used by the editor's serialize-out path.
        let payload = try_decode_component_payload(component_name, value).map_err(|message| {
            NodeError::ComponentDeserialize {
                component: component_name.clone(),
                message,
            }
        })?;
        let descriptor = resolve_component_for_payload(registry, component_name, &payload)?;
        let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields)
            .map_err(|message| NodeError::ComponentDeserialize {
                component: descriptor.name.to_string(),
                message,
            })?;
        (descriptor.deserialize_fn)(world, entity, &toml::Value::Table(fields))?;
    }

    Ok(())
}

/// Load a node file from a TOML string into a World.
pub fn load_node(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
) -> Result<NodeLoadResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    load_parsed(world, registry, node_file, &explicit_3d, None)
}

/// Like [`load_node`], but first expands any node instance nodes via
/// `resolver` (delta-merging their `overrides`) so instances materialize into
/// the world. Instance roots receive [`crate::NodeInstance`]; every expanded
/// member receives [`crate::NodeInstanceSource`].
pub fn load_node_with_resolver(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    resolver: &mut dyn crate::node_instance::NodeInstanceResolver,
) -> Result<NodeLoadResult, NodeError> {
    detect_transform_conflicts(toml_str)?;
    // Explicit-3d presence comes from the top-level file's raw text. Nodes
    // synthesized by instance expansion are validated by the strict instance
    // override path.
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file: NodeFile = toml::from_str(toml_str)?;
    let (expanded, metas) = crate::node_instance::expand_all_instances(node_file, resolver)?;
    load_parsed(world, registry, expanded, &explicit_3d, Some(metas))
}

/// Load an already-parsed world document into `world`, preserving authored node
/// UUIDs. Unlike reusable node-asset instantiation, a world document may have
/// one or more root nodes.
pub fn load_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<NodeLoadResult, NodeError> {
    let explicit_3d: HashSet<Uuid> = node_file
        .nodes
        .iter()
        .filter(|node| node.transform_3d.is_some())
        .map(|node| node.id)
        .collect();
    load_parsed(world, registry, node_file.clone(), &explicit_3d, None)
}

fn load_parsed(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    instance_meta: Option<Vec<crate::node_instance::InstanceRootMeta>>,
) -> Result<NodeLoadResult, NodeError> {
    // Validate UUID uniqueness within the file before spawning anything.
    validate_unique_node_ids(&node_file.nodes)?;

    // Check for UUID collisions with entities already in the world.
    for node in &node_file.nodes {
        if world.lookup_by_id(node.id).is_some() {
            return Err(NodeError::DuplicateUuid(node.id));
        }
    }
    validate_parent_refs(&node_file.nodes)?;

    // Resolve the authoritative per-node dimension from the required
    // `dimension` key and reject strict-hierarchy edge violations. Runs after
    // `validate_parent_refs` so all parent UUIDs are known to resolve in the
    // dimension map.
    let dims = resolve_node_dimensions(&node_file, explicit_3d)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dims)?;

    let sorted_nodes = topological_sort(&node_file.nodes);
    validate_sorted_node_count(sorted_nodes.len(), node_file.nodes.len())?;

    let mut uuid_to_entity: HashMap<Uuid, Entity> = HashMap::new();
    let mut all_entities = Vec::with_capacity(sorted_nodes.len());
    let mut root_entities = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // First pass: spawn entities and assign UUIDs.
    for node in &sorted_nodes {
        let entity = world.spawn();
        world.assign_specific_id(entity, node.id);
        uuid_to_entity.insert(node.id, entity);
        all_entities.push(entity);
    }

    // Second pass: set transforms and hierarchy.
    for node in &sorted_nodes {
        let entity = match spawned_entity(&uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, &all_entities);
                return Err(err);
            }
        };

        // Stamp the authoritative dimension marker from the resolved map and
        // attach the matching transform component(s): 3D gets LocalTransform3D,
        // 2D gets LocalTransform2D, general gets none (a general node carries no
        // transform of any kind, forever).
        let dimension = dims[&node.id];
        world.register_component::<NodeDimension>("NodeDimension");
        world.add_component(entity, dimension);
        match dimension {
            NodeDimension::General => {}
            NodeDimension::D2 => {
                let t2 = node.transform_2d.clone().unwrap_or_default();
                let local_2d = match local_transform_2d_from_data(node.id, &t2) {
                    Ok(local) => local,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.register_component::<LocalTransform2D>("LocalTransform2D");
                world.add_component(entity, local_2d);
            }
            NodeDimension::D3 => {
                let t3 = node.transform_3d.clone().unwrap_or_default();
                let local_transform = match local_transform_from_data(node.id, &t3) {
                    Ok(local_transform) => local_transform,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.register_component::<LocalTransform3D>("LocalTransform3D");
                world.add_component(entity, local_transform);
            }
        }

        world.register_component::<Name>("Name");
        if let Err(err) = validate_node_name(node.id, &node.name) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
        if !node.name.is_empty() {
            world.add_component(entity, Name::new(node.name.clone()));
        }

        match node.parent {
            Some(parent_uuid) => {
                let parent_entity = match spawned_entity(&uuid_to_entity, parent_uuid) {
                    Ok(parent_entity) => parent_entity,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.set_parent(entity, parent_entity);
            }
            None => {
                root_entities.push(entity);
            }
        }
    }

    // A world document must have at least one root node. Reusable node assets
    // keep their stricter single-root gate in `instantiate_node_file_internal`.
    if root_entities.is_empty() {
        despawn_entities(world, &all_entities);
        return Err(NodeError::InvalidRootCount(root_entities.len()));
    }

    // Third pass: deserialize components.
    for node in &sorted_nodes {
        let entity = match spawned_entity(&uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, &all_entities);
                return Err(err);
            }
        };

        if let Err(err) = deserialize_node_components(world, registry, entity, node) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
    }

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    for node in &sorted_nodes {
        if !node.scripts.is_empty() {
            let entity = match spawned_entity(&uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            let mut pending = PendingScriptFields::default();
            for (script_name, value) in &node.scripts {
                let Some(script_table) = value.as_table() else {
                    match toml::to_string(value) {
                        Ok(s) => {
                            pending.scripts.insert(script_name.clone(), s.into_bytes());
                        }
                        Err(e) => {
                            warnings.push(format!(
                                "Failed to serialize script fields for {} on node {}: {}",
                                script_name, node.id, e
                            ));
                        }
                    }
                    continue;
                };
                if !script_table_enabled(script_table) {
                    continue;
                }
                match toml::to_string(&script_fields_without_metadata(script_table)) {
                    Ok(s) => {
                        pending.scripts.insert(script_name.clone(), s.into_bytes());
                    }
                    Err(e) => {
                        warnings.push(format!(
                            "Failed to serialize script fields for {} on node {}: {}",
                            script_name, node.id, e
                        ));
                    }
                }
            }
            if !pending.scripts.is_empty() {
                world.register_component::<PendingScriptFields>("PendingScriptFields");
                world.add_component(entity, pending);
            }
        }
    }

    // Fifth pass: restore node instance metadata.
    match &instance_meta {
        // Expanded path: attach NodeInstance on each instance root and
        // NodeInstanceSource on every expanded member.
        Some(metas) => {
            if !metas.is_empty() {
                world.register_component::<NodeInstance>("NodeInstance");
                world.register_component::<NodeInstanceSource>("NodeInstanceSource");
            }
            for meta in metas {
                let root_entity = match spawned_entity(&uuid_to_entity, meta.instance_root_id) {
                    Ok(entity) => entity,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.add_component(
                    root_entity,
                    NodeInstance {
                        source_path: meta.source_path.clone(),
                    },
                );
                for member in &meta.members {
                    let entity = match spawned_entity(&uuid_to_entity, member.expanded_id) {
                        Ok(entity) => entity,
                        Err(err) => {
                            despawn_entities(world, &all_entities);
                            return Err(err);
                        }
                    };
                    world.add_component(
                        entity,
                        NodeInstanceSource {
                            source_path: member.source_path.clone(),
                            source_node: member.source_node_id,
                            instance_root: root_entity,
                        },
                    );
                }
                warnings.extend(meta.warnings.iter().cloned());
            }
        }
        // Legacy path (no resolver): tag instance nodes without expanding.
        None => {
            for node in &sorted_nodes {
                if let Some(ref instance_path) = node.instance {
                    let entity = match spawned_entity(&uuid_to_entity, node.id) {
                        Ok(entity) => entity,
                        Err(err) => {
                            despawn_entities(world, &all_entities);
                            return Err(err);
                        }
                    };
                    world.register_component::<NodeInstance>("NodeInstance");
                    world.add_component(
                        entity,
                        NodeInstance {
                            source_path: instance_path.clone(),
                        },
                    );
                }
            }
        }
    }

    // Propagate transforms. 2D and 3D operate on disjoint archetypes; running
    // both is safe and required when a single file mixes 2D and 3D root nodes.
    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();

    for warning in &warnings {
        eprintln!("[node] warning: {}", warning);
    }

    Ok(NodeLoadResult {
        node_id: node_file.header.id,
        node_name: node_file.header.name,
        root_entities,
        all_entities,
    })
}

/// Instantiate a reusable node asset from a TOML string into a World.
///
/// Unlike `load_node`, each entity receives a fresh UUID (via `assign_id`)
/// so the same source node asset can be instantiated multiple times without collisions.
/// An optional `root_transform` overrides the transform of root entities.
pub fn instantiate_node_asset(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_transform: Option<LocalTransform3D>,
) -> Result<NodeLoadResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_transform, None)
        .map(|result| result.load)
}

pub fn instantiate_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    root_transform: Option<LocalTransform3D>,
) -> Result<NodeLoadResult, NodeError> {
    // No raw TOML on this path, so explicit-3d presence is unavailable;
    // disagreement detection that depends on an explicit `[node.transform_3d]`
    // table cannot run for a caller that hands us an already-parsed file.
    instantiate_node_file_internal(
        world,
        registry,
        node_file.clone(),
        &HashSet::new(),
        root_transform,
        None,
    )
    .map(|result| result.load)
}

pub fn instantiate_node_asset_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_transform, source_path)
}

pub fn instantiate_node_file_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    // See `instantiate_node_file`: no raw TOML, so no explicit-3d presence set.
    instantiate_node_file_internal(
        world,
        registry,
        node_file.clone(),
        &HashSet::new(),
        root_transform,
        source_path,
    )
}

fn instantiate_node_asset_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    instantiate_node_file_internal(
        world,
        registry,
        node_file,
        &explicit_3d,
        root_transform,
        source_path,
    )
}

fn instantiate_node_file_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    root_transform: Option<LocalTransform3D>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    validate_unique_node_ids(&node_file.nodes)?;
    validate_parent_refs(&node_file.nodes)?;
    // Resolve authoritative per-node dimensions and reject strict-hierarchy edge
    // violations, so reusable node assets respect the same invariant as raw file
    // loads.
    let dims = resolve_node_dimensions(&node_file, explicit_3d)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dims)?;

    let sorted_nodes = topological_sort(&node_file.nodes);
    validate_sorted_node_count(sorted_nodes.len(), node_file.nodes.len())?;

    let mut uuid_to_entity: HashMap<Uuid, Entity> = HashMap::new();
    let mut all_entities = Vec::with_capacity(sorted_nodes.len());
    let mut root_entities = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // First pass: spawn entities and assign fresh UUIDs.
    for node in &sorted_nodes {
        let entity = world.spawn();
        world.assign_id(entity);
        uuid_to_entity.insert(node.id, entity);
        all_entities.push(entity);
    }

    // Second pass: set transforms and hierarchy.
    for node in &sorted_nodes {
        let entity = match spawned_entity(&uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, &all_entities);
                return Err(err);
            }
        };

        let is_root = node.parent.is_none();

        // Stamp the authoritative dimension marker from the resolved map and
        // attach matching transform component(s). The `root_transform` override
        // is a 3D-root affordance; general nodes carry no transform of any kind.
        let dimension = dims[&node.id];

        // Root placement (root_transform / WorldPose) is only meaningful for a
        // 3D-rooted asset. A general root has no transform to place, and a 2D
        // placement override is not part of this API; both fail loudly rather
        // than dropping the caller's intent.
        if is_root && root_transform.is_some() && dimension != NodeDimension::D3 {
            despawn_entities(world, &all_entities);
            return Err(NodeError::InvalidRootPlacement {
                node: node.id,
                root_kind: dimension.as_serialized_key().to_string(),
            });
        }

        world.register_component::<NodeDimension>("NodeDimension");
        world.add_component(entity, dimension);
        match dimension {
            NodeDimension::General => {}
            NodeDimension::D2 => {
                let t2 = node.transform_2d.clone().unwrap_or_default();
                let local_2d = match local_transform_2d_from_data(node.id, &t2) {
                    Ok(local) => local,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.register_component::<LocalTransform2D>("LocalTransform2D");
                world.add_component(entity, local_2d);
            }
            NodeDimension::D3 => {
                let t3 = node.transform_3d.clone().unwrap_or_default();
                let local_transform = if is_root {
                    if let Some(t) = root_transform {
                        match validate_root_transform_override(node.id, t) {
                            Ok(local_transform) => local_transform,
                            Err(err) => {
                                despawn_entities(world, &all_entities);
                                return Err(err);
                            }
                        }
                    } else {
                        match local_transform_from_data(node.id, &t3) {
                            Ok(local_transform) => local_transform,
                            Err(err) => {
                                despawn_entities(world, &all_entities);
                                return Err(err);
                            }
                        }
                    }
                } else {
                    match local_transform_from_data(node.id, &t3) {
                        Ok(local_transform) => local_transform,
                        Err(err) => {
                            despawn_entities(world, &all_entities);
                            return Err(err);
                        }
                    }
                };
                world.register_component::<LocalTransform3D>("LocalTransform3D");
                world.add_component(entity, local_transform);
            }
        }

        world.register_component::<Name>("Name");
        if let Err(err) = validate_node_name(node.id, &node.name) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
        if !node.name.is_empty() {
            world.add_component(entity, Name::new(node.name.clone()));
        }

        match node.parent {
            Some(parent_uuid) => {
                let parent_entity = match spawned_entity(&uuid_to_entity, parent_uuid) {
                    Ok(parent_entity) => parent_entity,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.set_parent(entity, parent_entity);
            }
            None => {
                root_entities.push(entity);
            }
        }
    }

    // A reusable node asset must have exactly one root node.
    if root_entities.len() != 1 {
        despawn_entities(world, &all_entities);
        return Err(NodeError::InvalidRootCount(root_entities.len()));
    }

    if let Some(source_path) = source_path {
        let instance_root = root_entities[0];
        world.register_component::<NodeInstanceSource>("NodeInstanceSource");
        for node in &sorted_nodes {
            let entity = match spawned_entity(&uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            world.add_component(
                entity,
                NodeInstanceSource {
                    source_path: source_path.to_string(),
                    source_node: node.id,
                    instance_root,
                },
            );
        }
    }

    // Third pass: deserialize components.
    for node in &sorted_nodes {
        let entity = match spawned_entity(&uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, &all_entities);
                return Err(err);
            }
        };

        if let Err(err) = deserialize_node_components(world, registry, entity, node) {
            despawn_entities(world, &all_entities);
            return Err(err);
        }
    }

    // Map each authoring NodeId to the fresh NodeId assigned during this
    // instantiation. Node/component-ref script fields store the *authoring*
    // NodeId of their target; for refs that point inside this same asset we
    // rewrite them to the freshly-spawned NodeId below so the reference resolves
    // within the new instance instead of dangling on the unused authoring UUID.
    let authoring_to_new: HashMap<Uuid, Uuid> = uuid_to_entity
        .iter()
        .filter_map(|(authoring_id, entity)| {
            world
                .get_entity_id(*entity)
                .map(|new_id| (*authoring_id, new_id))
        })
        .collect();

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    for node in &sorted_nodes {
        if !node.scripts.is_empty() {
            let entity = match spawned_entity(&uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            let mut pending = PendingScriptFields::default();
            for (script_name, value) in &node.scripts {
                let Some(script_table) = value.as_table() else {
                    let mut value = value.clone();
                    remap_node_ref_fields(world, script_name, &mut value, &authoring_to_new);
                    match toml::to_string(&value) {
                        Ok(s) => {
                            pending.scripts.insert(script_name.clone(), s.into_bytes());
                        }
                        Err(e) => {
                            warnings.push(format!(
                                "Failed to serialize script fields for {} on node {}: {}",
                                script_name, node.id, e
                            ));
                        }
                    }
                    continue;
                };
                if !script_table_enabled(script_table) {
                    continue;
                }
                let mut value = toml::Value::Table(script_fields_without_metadata(script_table));
                remap_node_ref_fields(world, script_name, &mut value, &authoring_to_new);
                match toml::to_string(&value) {
                    Ok(s) => {
                        pending.scripts.insert(script_name.clone(), s.into_bytes());
                    }
                    Err(e) => {
                        warnings.push(format!(
                            "Failed to serialize script fields for {} on node {}: {}",
                            script_name, node.id, e
                        ));
                    }
                }
            }
            if !pending.scripts.is_empty() {
                world.register_component::<PendingScriptFields>("PendingScriptFields");
                world.add_component(entity, pending);
            }
        }
    }

    // Propagate transforms. 2D and 3D operate on disjoint archetypes; running
    // both is safe and required when a single file mixes 2D and 3D root nodes.
    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();

    for warning in &warnings {
        eprintln!("[node] warning: {}", warning);
    }

    Ok(NodeInstantiationResult {
        load: NodeLoadResult {
            node_id: node_file.header.id,
            node_name: node_file.header.name,
            root_entities,
            all_entities,
        },
        source_entities: uuid_to_entity,
    })
}

/// Rewrite node/component-ref UUIDs in a single script's field table so refs
/// that target nodes within this instantiated asset resolve to the freshly
/// spawned nodes.
///
/// Node and component refs serialize as a node's authoring NodeId (a UUID
/// string, tagged [`FIELD_TAG_NODE_REF`] in the field map). After
/// instantiation every node has a *new* NodeId, so a stored authoring UUID
/// would resolve to nothing. For each node-ref field we look the stored UUID up
/// in `authoring_to_new` and, when it names a node from this same asset, swap in
/// the new UUID. Refs to nodes outside this asset (absent from the map) and
/// asset refs ([`FIELD_TAG_ASSET_REF`], whose AssetId is stable) are left
/// untouched. A no-op when no field map is loaded or the script type is unknown.
fn remap_node_ref_fields(
    world: &World,
    script_name: &str,
    value: &mut toml::Value,
    authoring_to_new: &HashMap<Uuid, Uuid>,
) {
    use acacia_scripting_core::field_map::{FieldMapResource, FIELD_TAG_NODE_REF};

    let Some(table) = value.as_table_mut() else {
        return;
    };

    let Some(field_map) = world.get_resource::<FieldMapResource>() else {
        return;
    };
    let Some(entry) = field_map.get_by_name(script_name) else {
        return;
    };

    for field in &entry.fields {
        if field.type_tag != FIELD_TAG_NODE_REF {
            continue;
        }
        let Some(toml::Value::String(stored)) = table.get(&field.name) else {
            continue;
        };
        let Ok(authoring_id) = Uuid::parse_str(stored) else {
            continue;
        };
        if let Some(new_id) = authoring_to_new.get(&authoring_id) {
            table.insert(field.name.clone(), toml::Value::String(new_id.to_string()));
        }
    }
}

/// Read a node file from disk.
pub fn read_node_file(path: &Path) -> Result<String, NodeError> {
    let content = fs::read_to_string(path)?;
    Ok(content)
}

/// Sort nodes topologically: parents before children, siblings by order.
pub(crate) fn topological_sort(nodes: &[NodeData]) -> Vec<&NodeData> {
    let uuid_set: HashMap<Uuid, &NodeData> = nodes.iter().map(|n| (n.id, n)).collect();

    let mut roots: Vec<&NodeData> = Vec::new();
    let mut children_map: HashMap<Uuid, Vec<&NodeData>> = HashMap::new();

    for node in nodes {
        match node.parent {
            Some(parent_uuid) if uuid_set.contains_key(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(node);
            }
            _ => {
                roots.push(node);
            }
        }
    }

    // Sort siblings by order.
    roots.sort_by_key(|n| n.order);
    for children in children_map.values_mut() {
        children.sort_by_key(|n| n.order);
    }

    // BFS to produce topological order.
    let mut result = Vec::with_capacity(nodes.len());
    let mut queue = std::collections::VecDeque::new();

    for root in &roots {
        queue.push_back(*root);
    }

    while let Some(node) = queue.pop_front() {
        result.push(node);
        if let Some(children) = children_map.get(&node.id) {
            for child in children {
                queue.push_back(child);
            }
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::NodeComponentRegistry;
    use crate::save::{save_node, to_toml_string};
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
        FieldDescriptor, FieldType,
    };
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
    use acacia_ecs::World;
    use glam::{Quat, Vec3};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct Health {
        hp: u32,
        max_hp: u32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct Speed {
        value: f32,
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<NodeDimension>("NodeDimension");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<Health>("Health");
        world.register_component::<Speed>("Speed");
        world
    }

    fn setup_registry() -> NodeComponentRegistry {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<Health>(
            "Health",
            vec![
                FieldDescriptor::new("hp", "HP", FieldType::U32),
                FieldDescriptor::new("max_hp", "Max HP", FieldType::U32),
            ],
        );
        registry.register_with_fields::<Speed>(
            "Speed",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );
        registry
    }

    struct StaticResolver(NodeFile);
    impl crate::node_instance::NodeInstanceResolver for StaticResolver {
        fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
            Ok(self.0.clone())
        }
    }

    fn health_component(hp: i64, max_hp: i64) -> toml::Value {
        let mut health = toml::Table::new();
        health.insert("hp".to_string(), toml::Value::Integer(hp));
        health.insert("max_hp".to_string(), toml::Value::Integer(max_hp));
        let mut comps = toml::Table::new();
        comps.insert("Health".to_string(), toml::Value::Table(health));
        toml::Value::Table(comps)
    }

    #[test]
    fn load_node_with_resolver_expands_instance_and_applies_override() {
        let mut world = setup_world();
        world.register_component::<NodeInstance>("NodeInstance");
        world.register_component::<NodeInstanceSource>("NodeInstanceSource");
        let registry = setup_registry();

        // NodeAsset: one root "Grunt" with Health { hp = 10, max_hp = 100 }.
        let node_asset = NodeFile {
            header: crate::file::NodeHeader {
                id: Uuid::from_u128(0x500),
                name: "enemy".to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::from_u128(0x501),
                name: "Grunt".to_string(),
                order: 0,
                parent: None,
                dimension: Some("3d".to_string()),
                transform_3d: Some(Transform3DData::default()),
                transform_2d: None,
                components: health_component(10, 100).as_table().cloned().unwrap(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        };

        let instance_id = Uuid::from_u128(0xF00);
        let world_toml = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "world"
format_version = 1

[[node]]
id = "{instance_id}"
name = "EnemyInstance"
dimension = "3d"
instance = "node_asset://enemy"

[node.transform_3d]
position = [10.0, 0.0, -5.0]

[node.overrides.components.Health]
max_hp = 50
"#
        );

        let mut resolver = StaticResolver(node_asset);
        let result =
            load_node_with_resolver(&mut world, &registry, &world_toml, &mut resolver).unwrap();
        assert_eq!(result.all_entities.len(), 1);

        let entity = world
            .lookup_by_id(instance_id)
            .expect("instance root spawned");
        let health = world
            .get_component::<Health>(entity)
            .expect("Health merged");
        assert_eq!(health.max_hp, 50, "override applied");
        assert_eq!(health.hp, 10, "node_asset baseline preserved");

        let instance = world
            .get_component::<NodeInstance>(entity)
            .expect("NodeInstance on root");
        assert_eq!(instance.source_path, "node_asset://enemy");

        let source = world
            .get_component::<NodeInstanceSource>(entity)
            .expect("NodeInstanceSource on member");
        assert_eq!(source.source_node, Uuid::from_u128(0x501));
        assert_eq!(source.instance_root, entity);

        // Placement transform comes from the instance node, not the node_asset.
        let local = world.get_component::<LocalTransform3D>(entity).unwrap();
        assert_eq!(local.position, Vec3::new(10.0, 0.0, -5.0));
    }

    #[test]
    fn fully_qualified_descriptor_key_loads_without_short_alias_fallback() {
        let mut registry = NodeComponentRegistry::new();
        let descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.node.Speed").expect("valid descriptor key"),
            "Speed",
            "Speed",
            ComponentCategory::Custom("node".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        registry.register_with_component_descriptor::<Speed>("Speed", descriptor);
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Descriptor Key"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."acacia.node.Speed"]
value = 2.5
"#;

        let result = load_node(&mut world, &registry, toml_str).expect("descriptor key loads");
        let entity = result.all_entities[0];
        assert_eq!(
            *world.get_component::<Speed>(entity).expect("Speed loaded"),
            Speed { value: 2.5 },
        );
    }

    #[test]
    fn unregistered_short_component_alias_is_rejected() {
        let registry = setup_registry();
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Alias Rejection"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.SpeedAlias]
value = 2.5
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(
            result,
            Err(NodeError::UnknownComponent(component)) if component == "SpeedAlias"
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn ten_entity_integration() {
        let mut world = setup_world();
        let registry = setup_registry();

        // Create 10 entities with 3-deep hierarchy.
        let root1 = world.spawn();
        world.assign_id(root1);
        world.add_component(
            root1,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            root1,
            Health {
                hp: 100,
                max_hp: 100,
            },
        );

        let root2 = world.spawn();
        world.assign_id(root2);
        world.add_component(root2, LocalTransform3D::default());
        world.set_parent(root2, root1);

        let mut entities = vec![root1, root2];

        // 4 children of root1
        for i in 0..4 {
            let child = world.spawn();
            world.assign_id(child);
            world.add_component(
                child,
                LocalTransform3D {
                    position: Vec3::new(0.0, i as f32, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            world.add_component(
                child,
                Speed {
                    value: i as f32 * 2.0,
                },
            );
            world.set_parent(child, root1);
            entities.push(child);
        }

        // 2 children of root2
        for i in 0..2 {
            let child = world.spawn();
            world.assign_id(child);
            world.add_component(
                child,
                LocalTransform3D {
                    position: Vec3::new(0.0, 0.0, i as f32),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            world.set_parent(child, root2);
            entities.push(child);
        }

        // 2 grandchildren of the first child of root1
        let first_child = entities[2];
        for i in 0..2 {
            let grandchild = world.spawn();
            world.assign_id(grandchild);
            world.add_component(
                grandchild,
                LocalTransform3D {
                    position: Vec3::new(i as f32, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            world.add_component(grandchild, Health { hp: 50, max_hp: 50 });
            world.set_parent(grandchild, first_child);
            entities.push(grandchild);
        }

        assert_eq!(entities.len(), 10);

        // Save reads the authoritative dimension marker; these are all 3D nodes.
        for &entity in &entities {
            world.add_component(entity, NodeDimension::D3);
        }

        // Save
        let node_file_id = Uuid::new_v4();
        let tree = save_node(&world, &registry, node_file_id, "Integration", &entities).unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        // Load into fresh world
        let mut world2 = setup_world();
        let result = load_node(&mut world2, &registry, &toml_str).unwrap();

        assert_eq!(result.all_entities.len(), 10);
        assert_eq!(result.node_name, "Integration");

        // Verify every entity's UUID matches
        for &entity in &entities {
            let uuid = world.get_entity_id(entity).unwrap();
            let loaded_entity = world2.lookup_by_id(uuid).unwrap();
            assert!(world2.is_alive(loaded_entity));

            // Verify transforms match
            let orig_lt = world.get_component::<LocalTransform3D>(entity).unwrap();
            let loaded_lt = world2
                .get_component::<LocalTransform3D>(loaded_entity)
                .unwrap();
            assert_eq!(orig_lt.position, loaded_lt.position);
            assert_eq!(orig_lt.scale, loaded_lt.scale);
        }

        // Verify components round-tripped
        let root1_uuid = world.get_entity_id(root1).unwrap();
        let loaded_root1 = world2.lookup_by_id(root1_uuid).unwrap();
        let health = world2.get_component::<Health>(loaded_root1).unwrap();
        assert_eq!(
            *health,
            Health {
                hp: 100,
                max_hp: 100
            }
        );
    }

    #[test]
    fn round_trip_identity() {
        let mut world1 = setup_world();
        let registry = setup_registry();

        let root = world1.spawn();
        world1.assign_id(root);
        world1.add_component(root, NodeDimension::D3);
        world1.add_component(
            root,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world1.add_component(
            root,
            Health {
                hp: 42,
                max_hp: 100,
            },
        );

        let child = world1.spawn();
        world1.assign_id(child);
        world1.add_component(child, NodeDimension::D3);
        world1.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(4.0, 5.0, 6.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world1.add_component(child, Speed { value: 3.5 });
        world1.set_parent(child, root);

        let node_file_id = Uuid::new_v4();
        let tree1 = save_node(
            &world1,
            &registry,
            node_file_id,
            "RoundTrip",
            &[root, child],
        )
        .unwrap();
        let toml1 = to_toml_string(&tree1).unwrap();

        // Load into world2
        let mut world2 = setup_world();
        let result = load_node(&mut world2, &registry, &toml1).unwrap();

        // Save world2
        let tree2 = save_node(
            &world2,
            &registry,
            node_file_id,
            "RoundTrip",
            &result.all_entities,
        )
        .unwrap();
        let toml2 = to_toml_string(&tree2).unwrap();

        assert_eq!(toml1, toml2);
    }

    #[test]
    fn missing_parent_errors_without_spawning() {
        let registry = setup_registry();
        let missing_parent = "00000000-0000-0000-0000-fffffffffff0";
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Missing Parent Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Orphan"
order = 0
dimension = "3d"
parent = "00000000-0000-0000-0000-fffffffffff0"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, toml_str);

        assert!(matches!(
            result,
            Err(NodeError::MissingParent(parent)) if parent.to_string() == missing_parent
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn non_finite_transform_errors_without_spawning() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Transform Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadTransform"
order = 0
dimension = "3d"

[node.transform_3d]
position = [nan, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, toml_str);

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "LocalTransform3D" && message.contains("position[0]")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn zero_length_rotation_errors_without_spawning() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Rotation Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 0.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, toml_str);

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "LocalTransform3D" && message.contains("non-zero length")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn non_unit_rotation_is_normalized_on_load() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Normalize Rotation Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "ScaledRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 2.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, toml_str).unwrap();
        let entity = result.all_entities[0];
        let transform = world.get_component::<LocalTransform3D>(entity).unwrap();

        assert!((transform.rotation.length() - 1.0).abs() < 1e-6);
        assert!(transform.rotation.abs_diff_eq(Quat::IDENTITY, 1e-6));
    }

    #[test]
    fn instantiate_node_asset_rejects_invalid_root_transform_override() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Root Override Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = instantiate_node_asset(
            &mut world,
            &registry,
            toml_str,
            Some(LocalTransform3D {
                position: Vec3::new(f32::INFINITY, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }),
        );

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "LocalTransform3D" && message.contains("root_transform.position[0]")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn instantiate_node_asset_rejects_duplicate_source_uuids_without_spawning() {
        let registry = setup_registry();
        let duplicate_id = "00000000-0000-0000-0000-000000000010";
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Duplicate NodeAsset Node Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

        assert!(matches!(
            result,
            Err(NodeError::DuplicateUuid(id)) if id.to_string() == duplicate_id
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn instantiate_node_asset_rejects_multiple_roots_without_spawning() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Multi Root NodeAsset Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000011"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

        assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn unknown_component_errors() {
        let registry = setup_registry();
        let unknown_id = "99999999-0000-0000-0000-000000000001";
        let toml_str = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Unknown Component Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{unknown_id}"]

[node.components."{unknown_id}".fields]
"#
        );

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, &toml_str);

        assert!(matches!(
            result,
            Err(NodeError::UnknownComponent(component)) if component == unknown_id
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn invalid_node_name_errors_without_spawning() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "bad/name"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, toml_str);

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "Name" && message.contains("reserved character")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn malformed_descriptor_envelope_errors() {
        let registry = setup_registry();
        let descriptor_id = registry
            .get_by_name("Speed")
            .expect("Speed descriptor registered")
            .component_descriptor
            .id;
        let toml_str = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Descriptor Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{descriptor_id}"]
fields = 1
"#
        );

        let mut world = setup_world();
        let result = load_node(&mut world, &registry, &toml_str);

        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, .. }) if component == descriptor_id.to_string()
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn short_component_alias_is_rejected() {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<Speed>(
            "SpriteRenderer2D",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Speed>("Speed");

        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Short Alias Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.SpriteRenderer]
value = 3.5
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(
            result,
            Err(NodeError::UnknownComponent(component)) if component == "SpriteRenderer"
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn load_attaches_pending_script_fields() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Fields Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
Target = [10.0, 0.0, 0.0]
"#;

        let mut world = setup_world();
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        let result = load_node(&mut world, &registry, toml_str).unwrap();

        let entity = result.all_entities[0];
        let pending = world
            .get_component::<PendingScriptFields>(entity)
            .expect("entity must have PendingScriptFields");

        assert!(pending.scripts.contains_key("EnemyAI"));
        let enemy_blob = &pending.scripts["EnemyAI"];
        let enemy_toml = std::str::from_utf8(enemy_blob).unwrap();
        let parsed: toml::Table = toml::from_str(enemy_toml).unwrap();
        assert_eq!(parsed["Speed"], toml::Value::Float(5.0));
    }

    #[test]
    fn load_skips_disabled_pending_script_fields() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Disabled Script Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnabledAI]
Speed = 5.0

[node.scripts.DisabledAI]
Speed = 7.0

[node.scripts.DisabledAI.__acacia]
enabled = false
"#;

        let mut world = setup_world();
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        let result = load_node(&mut world, &registry, toml_str).unwrap();

        let entity = result.all_entities[0];
        let pending = world
            .get_component::<PendingScriptFields>(entity)
            .expect("enabled script should still create PendingScriptFields");

        assert!(pending.scripts.contains_key("EnabledAI"));
        assert!(!pending.scripts.contains_key("DisabledAI"));
        let enabled_toml = std::str::from_utf8(&pending.scripts["EnabledAI"]).unwrap();
        let parsed: toml::Table = toml::from_str(enabled_toml).unwrap();
        assert!(!parsed.contains_key(crate::file::SCRIPT_METADATA_TABLE));
    }

    #[test]
    fn load_no_scripts_no_pending_component() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "No Scripts"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Plain"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let mut world = setup_world();
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        let result = load_node(&mut world, &registry, toml_str).unwrap();

        let entity = result.all_entities[0];
        assert!(
            world.get_component::<PendingScriptFields>(entity).is_none(),
            "entity without scripts must not have PendingScriptFields"
        );
    }

    #[test]
    fn save_preserves_pending_script_fields() {
        let registry = setup_registry();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#;

        let mut world = setup_world();
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        let result = load_node(&mut world, &registry, toml_str).unwrap();

        // Save back and verify scripts table is preserved.
        let tree = save_node(
            &world,
            &registry,
            result.node_id,
            &result.node_name,
            &result.all_entities,
        )
        .unwrap();

        assert!(
            !tree.nodes[0].scripts.is_empty(),
            "scripts table must be preserved"
        );
        assert!(tree.nodes[0].scripts.contains_key("EnemyAI"));

        let enemy = &tree.nodes[0].scripts["EnemyAI"];
        if let toml::Value::Table(t) = enemy {
            assert_eq!(t["Speed"], toml::Value::Float(5.0));
        } else {
            panic!("scripts.EnemyAI must be a table");
        }
    }

    /// Instantiating a node asset whose script holds a node-ref pointing at a
    /// sibling node in the same asset must rewrite the stored authoring UUID to
    /// the sibling's freshly-spawned NodeId, so the reference resolves inside the
    /// new instance instead of dangling on the unused authoring UUID.
    #[test]
    fn instantiate_remaps_node_ref_to_freshly_spawned_sibling() {
        use acacia_scripting_core::field_map::{
            FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
        };

        // The script type "RefHolder" has a single node-ref field "TargetNode"
        // occupying a 16-byte UUID slot (tag 18), mirroring the C# generator.
        let entry = FieldBlobEntry {
            type_id: 0xF00D_0001_u64, // arbitrary; only the name mapping is exercised here
            blob_size: 16,
            blob_alignment: 1,
            fields: vec![FieldEntry {
                type_tag: FIELD_TAG_NODE_REF,
                ecs_offset: 0,
                name: "TargetNode".to_owned(),
            }],
            dynamic_fields: Vec::new(),
        };
        let type_id = entry.type_id;
        let mut field_map = FieldMapResource::from_entries(vec![entry]);
        field_map.register_name("RefHolder".to_owned(), type_id);

        let mut world = setup_world();
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        world.insert_resource(field_map);
        let registry = setup_registry();

        // Two sibling nodes; the parent's RefHolder script references the child by
        // its AUTHORING NodeId. Both nodes get fresh NodeIds on instantiate.
        let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
        let child_authoring = "00000000-0000-0000-0000-0000000000b0";
        let toml_str = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{child_authoring}"

[[node]]
id = "{child_authoring}"
name = "Child"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result =
            instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
                .expect("instantiate must succeed");

        // The fresh NodeId the child was actually spawned with.
        let child_authoring_uuid = Uuid::parse_str(child_authoring).unwrap();
        let child_entity = result.source_entities[&child_authoring_uuid];
        let child_new_id = world
            .get_entity_id(child_entity)
            .expect("spawned child must have a NodeId");

        // Sanity: the fresh id must differ from the authoring id (it was reassigned).
        assert_ne!(child_new_id, child_authoring_uuid);

        // The parent's stored ref must now equal the child's fresh NodeId.
        let parent_authoring_uuid = Uuid::parse_str(parent_authoring).unwrap();
        let parent_entity = result.source_entities[&parent_authoring_uuid];
        let pending = world
            .get_component::<PendingScriptFields>(parent_entity)
            .expect("parent must have PendingScriptFields");
        let stored = std::str::from_utf8(&pending.scripts["RefHolder"]).unwrap();
        let parsed: toml::Table = toml::from_str(stored).unwrap();
        assert_eq!(
            parsed["TargetNode"].as_str(),
            Some(child_new_id.to_string().as_str()),
            "node ref must be remapped to the child's freshly-spawned NodeId"
        );
    }

    /// A node ref pointing OUTSIDE the asset (an authoring UUID not present among
    /// the instantiated nodes) is left untouched — there is nothing to remap it to.
    #[test]
    fn instantiate_leaves_external_node_ref_untouched() {
        use acacia_scripting_core::field_map::{
            FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
        };

        let entry = FieldBlobEntry {
            type_id: 0xF00D_0002_u64,
            blob_size: 16,
            blob_alignment: 1,
            fields: vec![FieldEntry {
                type_tag: FIELD_TAG_NODE_REF,
                ecs_offset: 0,
                name: "TargetNode".to_owned(),
            }],
            dynamic_fields: Vec::new(),
        };
        let type_id = entry.type_id;
        let mut field_map = FieldMapResource::from_entries(vec![entry]);
        field_map.register_name("RefHolder".to_owned(), type_id);

        let mut world = setup_world();
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        world.insert_resource(field_map);
        let registry = setup_registry();

        let external = "00000000-0000-0000-0000-0000000000ff";
        let toml_str = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "External Ref Asset"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000a0"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{external}"
"#
        );

        let result =
            instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
                .expect("instantiate must succeed");

        let root_authoring = Uuid::parse_str("00000000-0000-0000-0000-0000000000a0").unwrap();
        let root_entity = result.source_entities[&root_authoring];
        let pending = world
            .get_component::<PendingScriptFields>(root_entity)
            .expect("root must have PendingScriptFields");
        let stored = std::str::from_utf8(&pending.scripts["RefHolder"]).unwrap();
        let parsed: toml::Table = toml::from_str(stored).unwrap();
        assert_eq!(
            parsed["TargetNode"].as_str(),
            Some(external),
            "external node ref must be left untouched"
        );
    }
}

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use crate::registry::NodeComponentRegistry;
    use crate::save::{save_node, to_toml_string};
    use acacia_api_desc::{FieldDescriptor, FieldType};
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
    use acacia_ecs::World;
    use glam::{Quat, Vec3};
    use proptest::prelude::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct TestSpeed {
        value: f32,
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<TestSpeed>("TestSpeed");
        world
    }

    fn setup_registry() -> NodeComponentRegistry {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<TestSpeed>(
            "TestSpeed",
            vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
        );
        registry
    }

    fn build_random_tree(
        entity_count: usize,
        max_depth: usize,
        speeds: &[f32],
        positions: &[(f32, f32, f32)],
    ) -> (World, NodeComponentRegistry, Vec<Entity>) {
        let mut world = setup_world();
        let registry = setup_registry();

        world.register_component::<NodeDimension>("NodeDimension");
        let mut entities = Vec::with_capacity(entity_count);
        for i in 0..entity_count {
            let e = world.spawn();
            world.assign_id(e);

            // Save reads the authoritative dimension marker; these are 3D nodes.
            world.add_component(e, NodeDimension::D3);
            let pos = positions.get(i).copied().unwrap_or((0.0, 0.0, 0.0));
            world.add_component(
                e,
                LocalTransform3D {
                    position: Vec3::new(pos.0, pos.1, pos.2),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );

            if let Some(&speed) = speeds.get(i) {
                if speed > 0.0 {
                    world.add_component(e, TestSpeed { value: speed });
                }
            }

            entities.push(e);
        }

        // Build hierarchy: each non-root entity picks a parent from earlier entities.
        // Limit depth by tracking each entity's depth.
        let mut depths = vec![0usize; entity_count];
        for i in 1..entity_count {
            // Find a valid parent: any entity before us with depth < max_depth.
            let parent_idx = i % i.max(1);
            if depths[parent_idx] < max_depth {
                world.set_parent(entities[i], entities[parent_idx]);
                depths[i] = depths[parent_idx] + 1;
            }
        }

        (world, registry, entities)
    }

    proptest! {
        #[test]
        fn random_node_round_trip(
            entity_count in 1usize..20,
            max_depth in 1usize..5,
            speeds in proptest::collection::vec(0.0f32..100.0, 1..20),
            positions in proptest::collection::vec(
                (-100.0f32..100.0, -100.0f32..100.0, -100.0f32..100.0),
                1..20,
            ),
        ) {
            let (world, registry, entities) = build_random_tree(
                entity_count,
                max_depth,
                &speeds,
                &positions,
            );

            let node_file_id = Uuid::new_v4();
            let tree = save_node(&world, &registry, node_file_id, "PropTest", &entities).unwrap();
            let toml_str = to_toml_string(&tree).unwrap();

            let mut world2 = setup_world();
            let result = load_node(&mut world2, &registry, &toml_str).unwrap();

            let tree2 = save_node(&world2, &registry, node_file_id, "PropTest", &result.all_entities).unwrap();
            let toml2 = to_toml_string(&tree2).unwrap();

            prop_assert_eq!(toml_str, toml2, "round-trip identity failed");
        }
    }
}

#[cfg(test)]
mod error_variant_tests {
    //! Coverage for loader validation error paths not exercised elsewhere:
    //! world-UUID collision, cyclic hierarchies, 2D transform validation,
    //! node-name rules, and the `load_node` root-count guard. Every error path
    //! must leave the world unspawned.

    use super::*;
    use crate::registry::NodeComponentRegistry;
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
    use acacia_ecs::{Disabled, DisabledByParent, World};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    /// A node UUID that collides with an entity already in the world is rejected
    /// (the collision-with-existing-world branch, distinct from in-file dupes).
    #[test]
    fn world_uuid_collision_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();

        let uuid = Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap();
        let existing = world.spawn();
        world.assign_specific_id(existing, uuid);

        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Collision Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Dup"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(result, Err(NodeError::DuplicateUuid(u)) if u == uuid));
        // Only the pre-existing entity remains; nothing was spawned.
        assert_eq!(world.alive_count(), 1);
    }

    /// A parent cycle (A -> B -> A) has no root, so topological sort drops nodes
    /// and the loader reports a cyclic/unreachable hierarchy.
    #[test]
    fn cyclic_hierarchy_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Cycle Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "A"
order = 0
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000020"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "B"
order = 1
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000010"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(result, Err(NodeError::CyclicInstance(_))));
        assert_eq!(world.alive_count(), 0);
    }

    /// Non-finite component in a `[node.transform_2d]` position is rejected
    /// during the typed transform parse.
    #[test]
    fn non_finite_2d_position_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Bad 2D Position"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Sprite"
order = 0
dimension = "2d"

[node.transform_2d]
position = [inf, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { message, .. }) if message.contains("position[0]")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    /// A non-finite `[node.transform_2d]` rotation scalar is rejected.
    #[test]
    fn non_finite_2d_rotation_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Bad 2D Rotation"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Sprite"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = nan
scale = [1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { message, .. })
                if message.contains("rotation must be finite")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    /// `.` and `..` are reserved node names.
    #[test]
    fn name_dot_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Dot Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "."
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "Name" && message.contains("cannot be")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    /// A control character in a node name is rejected.
    #[test]
    fn name_control_char_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        // The TOML basic string decodes "\n" to a literal newline (control char).
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Control Char Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Bad\nName"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str);
        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "Name" && message.contains("control character")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    /// A node name longer than 256 bytes is rejected.
    #[test]
    fn name_too_long_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let long_name = "a".repeat(257);
        let toml_str = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Long Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "{long_name}"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result = load_node(&mut world, &registry, &toml_str);
        assert!(matches!(
            result,
            Err(NodeError::ComponentDeserialize { component, message })
                if component == "Name" && message.contains("256")
        ));
        assert_eq!(world.alive_count(), 0);
    }

    #[test]
    fn load_node_allows_multiple_world_roots() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Two Roots Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        let result = load_node(&mut world, &registry, toml_str).unwrap();
        assert_eq!(result.root_entities.len(), 2);
        assert_eq!(result.all_entities.len(), 2);
        assert_eq!(world.alive_count(), 2);
        assert!(result
            .root_entities
            .iter()
            .all(|entity| world.get_component::<Parent>(*entity).is_none()));
    }

    #[test]
    fn load_node_propagates_disabled_markers() {
        let mut registry = NodeComponentRegistry::new();
        crate::plugin::register_disabled_node_descriptor(&mut registry);
        let mut world = setup_world();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Disabled Tree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."acacia.core.Disabled"]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "Child"
parent = "00000000-0000-0000-0000-000000000010"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        load_node(&mut world, &registry, toml_str).unwrap();
        let parent = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap())
            .unwrap();
        let child = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000020").unwrap())
            .unwrap();

        assert!(world.get_component::<Disabled>(parent).is_some());
        assert!(world.get_component::<DisabledByParent>(child).is_some());
        assert!(!world.is_active_in_hierarchy(child));
    }

    #[test]
    fn load_node_rejects_short_disabled_component_key() {
        let mut registry = NodeComponentRegistry::new();
        crate::plugin::register_disabled_node_descriptor(&mut registry);
        let mut world = setup_world();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Short Disabled"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Node"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Disabled]
"#;

        let err = load_node(&mut world, &registry, toml_str)
            .expect_err("short Disabled component key must be rejected");
        assert!(matches!(err, NodeError::UnknownComponent(component) if component == "Disabled"));
        assert_eq!(world.alive_count(), 0);
    }

    /// Every loaded entity carries a dimension marker matching the authored
    /// `dimension` key. A single file cannot mix dimensions, so the 2D and 3D
    /// cases load from separate files into one world.
    #[test]
    fn loaded_nodes_carry_authored_dimension_markers() {
        use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};

        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        // The 2D transform-propagation pass materializes GlobalTransform2D, so the
        // world must know both 2D transform types before loading a 2D node.
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");

        let toml_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Tree3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root3D"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
        let toml_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000002"
name = "Tree2D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "Root2D"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

        load_node(&mut world, &registry, toml_3d).unwrap();
        load_node(&mut world, &registry, toml_2d).unwrap();

        let root_3d = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap())
            .unwrap();
        let root_2d = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000020").unwrap())
            .unwrap();

        assert_eq!(
            crate::plugin::node_dimension(&world, root_3d),
            Some(NodeDimension::D3)
        );
        assert_eq!(
            crate::plugin::node_dimension(&world, root_2d),
            Some(NodeDimension::D2)
        );
    }

    /// A world set up to load 2D nodes: the 2D propagation pass materializes
    /// `GlobalTransform2D`, so both 2D transform types must be registered.
    fn setup_world_2d() -> World {
        use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
        let mut world = setup_world();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world
    }

    /// A strict file with general/2D/3D nodes loads with the authoritative marker
    /// taken from the `dimension` key, and each node carries exactly the
    /// transform components its kind dictates: 3D -> LocalTransform3D only, 2D ->
    /// LocalTransform2D only, general -> none. The dimensions can't be mixed in
    /// one file under the strict edge rule, so they load from separate files.
    #[test]
    fn dimension_key_is_authoritative_and_sets_components() {
        use acacia_ecs::transform2d::LocalTransform2D as Lt2;

        let registry = NodeComponentRegistry::new();
        let mut world = setup_world_2d();

        let toml_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a1"
name = "StrictThree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Root3D"
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
        let toml_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a2"
name = "StrictTwo"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b2"
name = "Root2D"
dimension = "2d"

[node.transform_2d]
position = [4.0, 5.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
        let toml_general = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a3"
name = "StrictGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b3"
name = "RootGeneral"
dimension = "general"
"#;

        load_node(&mut world, &registry, toml_3d).unwrap();
        load_node(&mut world, &registry, toml_2d).unwrap();
        load_node(&mut world, &registry, toml_general).unwrap();

        let node_3d = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b1").unwrap())
            .unwrap();
        let node_2d = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b2").unwrap())
            .unwrap();
        let node_general = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b3").unwrap())
            .unwrap();

        assert_eq!(
            crate::plugin::node_dimension(&world, node_3d),
            Some(NodeDimension::D3)
        );
        assert!(world.get_component::<LocalTransform3D>(node_3d).is_some());
        assert!(world.get_component::<Lt2>(node_3d).is_none());

        assert_eq!(
            crate::plugin::node_dimension(&world, node_2d),
            Some(NodeDimension::D2)
        );
        assert!(world.get_component::<Lt2>(node_2d).is_some());
        assert!(world.get_component::<LocalTransform3D>(node_2d).is_none());

        // A general node carries no transform component of any kind.
        assert_eq!(
            crate::plugin::node_dimension(&world, node_general),
            Some(NodeDimension::General)
        );
        assert!(world
            .get_component::<LocalTransform3D>(node_general)
            .is_none());
        assert!(world.get_component::<Lt2>(node_general).is_none());
    }

    /// A node missing the required `dimension` key is a parse error naming
    /// the node.
    #[test]
    fn missing_dimension_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c1"
name = "StrictNoDim"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d1"
name = "Root"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
        let result = load_node(&mut world, &registry, toml);
        assert!(
            matches!(
                result,
                Err(NodeError::MissingDimension(id))
                    if id == Uuid::parse_str("00000000-0000-0000-0000-0000000000d1").unwrap()
            ),
            "expected MissingDimension, got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0);
    }

    /// An unknown `dimension` string is rejected loudly rather than silently
    /// mishandled.
    #[test]
    fn unknown_dimension_string_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c2"
name = "StrictBadDim"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d2"
name = "Root"
dimension = "invalid"
"#;
        let result = load_node(&mut world, &registry, toml);
        assert!(
            matches!(
                result,
                Err(NodeError::UnknownDimension { ref value, .. }) if value == "invalid"
            ),
            "expected UnknownDimension, got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0);
    }

    /// An unknown `format_version` (above the maximum this build understands) is
    /// rejected with a clear error.
    #[test]
    fn unknown_format_version_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c3"
name = "V99"
format_version = 99

[[node]]
id = "00000000-0000-0000-0000-0000000000d3"
name = "Root"
dimension = "3d"
"#;
        let result = load_node(&mut world, &registry, toml);
        assert!(
            matches!(result, Err(NodeError::UnknownFormatVersion(99))),
            "expected UnknownFormatVersion(99), got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0);
    }

    /// Each dimension/transform-key disagreement is a parse error:
    /// 3d-with-transform_2d, 2d-with-transform_3d, general-with-transform_3d,
    /// general-with-transform_2d.
    #[test]
    fn dimension_transform_disagreement_rejected() {
        let registry = NodeComponentRegistry::new();

        let cases = [
            // dimension key, transform table block
            (
                "3d",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
            (
                "2d",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
            (
                "general",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
            (
                "general",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
        ];

        for (dim, transform_block) in cases {
            let mut world = setup_world_2d();
            let toml = format!(
                r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c4"
name = "StrictMismatch"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d4"
name = "Root"
dimension = "{dim}"

{transform_block}"#
            );
            let result = load_node(&mut world, &registry, &toml);
            assert!(
                matches!(result, Err(NodeError::DimensionTransformMismatch { .. })),
                "dimension={dim:?} with mismatched transform should be rejected, got {:?}",
                result
            );
            assert_eq!(world.alive_count(), 0, "no entities leaked for dim={dim:?}");
        }
    }

    /// Strict edge rules at load: a 2D node under a 3D parent, a 3D node
    /// under a 2D parent, and a dimensional (3D) node under a general parent are
    /// all rejected with `InvalidDimensionEdge`.
    #[test]
    fn strict_edge_violations_rejected() {
        let registry = NodeComponentRegistry::new();

        // 2D under 3D.
        let toml_2d_under_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e1"
name = "Edge2DUnder3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f1"
name = "Parent3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f2"
name = "Child2D"
parent = "00000000-0000-0000-0000-0000000000f1"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

        // 3D under 2D.
        let toml_3d_under_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e2"
name = "Edge3DUnder2D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f3"
name = "Parent2D"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f4"
name = "Child3D"
parent = "00000000-0000-0000-0000-0000000000f3"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        // Dimensional (3D) under general.
        let toml_3d_under_general = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e3"
name = "Edge3DUnderGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f5"
name = "ParentGeneral"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-0000000000f6"
name = "Child3D"
parent = "00000000-0000-0000-0000-0000000000f5"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

        for toml in [toml_2d_under_3d, toml_3d_under_2d, toml_3d_under_general] {
            let mut world = setup_world_2d();
            let result = load_node(&mut world, &registry, toml);
            assert!(
                matches!(result, Err(NodeError::InvalidDimensionEdge { .. })),
                "expected InvalidDimensionEdge, got {:?}",
                result
            );
            assert_eq!(world.alive_count(), 0);
        }
    }

    /// Strict edge rules at load: a general node under a dimensional parent
    /// and a general node under a general parent both load cleanly (a general
    /// node's parent may be any kind).
    #[test]
    fn general_under_any_parent_allowed() {
        let registry = NodeComponentRegistry::new();

        // General under 3D.
        let toml_general_under_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000e10"
name = "GeneralUnder3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000f10"
name = "Parent3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000f11"
name = "ChildGeneral"
parent = "00000000-0000-0000-0000-000000000f10"
dimension = "general"
"#;

        // General under general.
        let toml_general_under_general = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000e20"
name = "GeneralUnderGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000f20"
name = "RootGeneral"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-000000000f21"
name = "ChildGeneral"
parent = "00000000-0000-0000-0000-000000000f20"
dimension = "general"
"#;

        let mut world = setup_world();
        load_node(&mut world, &registry, toml_general_under_3d)
            .expect("general under 3D must load");
        let child_general = world
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f11").unwrap())
            .unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&world, child_general),
            Some(NodeDimension::General)
        );
        assert!(world
            .get_component::<LocalTransform3D>(child_general)
            .is_none());

        let mut world2 = setup_world();
        load_node(&mut world2, &registry, toml_general_under_general)
            .expect("general under general must load");
        let root_general = world2
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f20").unwrap())
            .unwrap();
        let child_general = world2
            .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f21").unwrap())
            .unwrap();
        assert_eq!(
            crate::plugin::node_dimension(&world2, root_general),
            Some(NodeDimension::General)
        );
        assert_eq!(
            crate::plugin::node_dimension(&world2, child_general),
            Some(NodeDimension::General)
        );
    }

    /// Root placement (`root_transform`) on a general-rooted asset is an explicit
    /// error: a general node has no transform to place.
    #[test]
    fn instantiate_root_transform_on_general_root_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "GeneralRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000ba"
name = "Root"
dimension = "general"
"#;
        let result = instantiate_node_asset(
            &mut world,
            &registry,
            toml,
            Some(LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }),
        );
        assert!(
            matches!(
                result,
                Err(NodeError::InvalidRootPlacement { ref root_kind, .. }) if root_kind == "general"
            ),
            "expected InvalidRootPlacement(general), got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0);
    }

    /// Root placement on a 2D-rooted asset is now an explicit error rather than a
    /// silent ignore (a 2D placement override is future work, not a silent miss).
    #[test]
    fn instantiate_root_transform_on_2d_root_rejected() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world_2d();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000ab"
name = "TwoDRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
        let result = instantiate_node_asset(
            &mut world,
            &registry,
            toml,
            Some(LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }),
        );
        assert!(
            matches!(
                result,
                Err(NodeError::InvalidRootPlacement { ref root_kind, .. }) if root_kind == "2d"
            ),
            "expected InvalidRootPlacement(2d), got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0);
    }

    /// Root placement on a 3D-rooted asset keeps working: the override replaces
    /// the root's authored position.
    #[test]
    fn instantiate_root_transform_on_3d_root_applies() {
        let registry = NodeComponentRegistry::new();
        let mut world = setup_world();
        let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000ac"
name = "ThreeDRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bc"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
        let result = instantiate_node_asset(
            &mut world,
            &registry,
            toml,
            Some(LocalTransform3D {
                position: Vec3::new(5.0, 6.0, 7.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            }),
        )
        .expect("3D-rooted asset accepts a root_transform override");
        let root = result.root_entities[0];
        let transform = world.get_component::<LocalTransform3D>(root).unwrap();
        assert_eq!(transform.position, Vec3::new(5.0, 6.0, 7.0));
    }
}
