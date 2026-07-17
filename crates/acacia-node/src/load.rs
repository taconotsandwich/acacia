#[cfg(feature = "scripting")]
use std::collections::BTreeSet;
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

#[cfg(feature = "scripting")]
use acacia_scripting_core::{PendingScriptFields, ReferenceId, ScriptReferenceTable};

use crate::error::NodeError;
use crate::file::{
    decode_component_fields, try_decode_component_payload, DecodedComponentPayload, NodeData,
    NodeFile, Transform2DData, Transform3DData,
};
#[cfg(feature = "scripting")]
use crate::file::{script_fields_without_metadata, script_table_enabled};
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

#[cfg(feature = "scripting")]
struct PreparedReferenceTables {
    tables: HashMap<Uuid, ScriptReferenceTable>,
    warnings: Vec<String>,
}

#[cfg(feature = "scripting")]
pub fn materialize_node_reference_table(
    node: &NodeData,
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
    registry: &NodeComponentRegistry,
) -> Result<Option<ScriptReferenceTable>, NodeError> {
    let mut node = node.clone();
    let (table, dropped) = node
        .refs
        .materialize(field_map.reference_schema())
        .map_err(|error| NodeError::ReferenceTable {
            node: node.id,
            message: error.to_string(),
        })?;
    if let Some((rid, type_id)) = dropped.first() {
        return Err(NodeError::ReferenceTable {
            node: node.id,
            message: format!(
                "serialized reference RID {rid} uses unknown concrete type ID {type_id:#018x}"
            ),
        });
    }
    let table = crate::reference_persistence::repair_and_sweep_node_references(
        &mut node,
        field_map,
        registry,
        table,
        &BTreeSet::new(),
    )
    .map_err(|message| NodeError::ReferenceTable {
        node: node.id,
        message,
    })?;
    Ok((!table.is_empty()).then_some(table))
}

#[cfg(feature = "scripting")]
fn prepare_reference_tables(
    world: &World,
    registry: &NodeComponentRegistry,
    nodes: &mut [NodeData],
) -> Result<PreparedReferenceTables, NodeError> {
    let field_map = match world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
    {
        Some(field_map) => field_map,
        None => {
            let Some(node) = nodes.iter().find(|node| !node.refs.is_empty()) else {
                return Ok(PreparedReferenceTables {
                    tables: HashMap::new(),
                    warnings: Vec::new(),
                });
            };
            return Err(NodeError::ReferenceFieldMapRequired { node: node.id });
        }
    };
    let schema = field_map.reference_schema();
    let mut tables = HashMap::new();
    let mut dropped_warnings = Vec::new();
    for node in nodes {
        if node.refs.is_empty() {
            continue;
        }
        let (table, dropped_entries) =
            node.refs
                .materialize(schema.clone())
                .map_err(|error| NodeError::ReferenceTable {
                    node: node.id,
                    message: error.to_string(),
                })?;
        let dropped = dropped_entries
            .iter()
            .map(|(rid, _)| ReferenceId::new(*rid))
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|error| NodeError::ReferenceTable {
                node: node.id,
                message: error.to_string(),
            })?;
        let table = crate::reference_persistence::repair_and_sweep_node_references(
            node, field_map, registry, table, &dropped,
        )
        .map_err(|message| NodeError::ReferenceTable {
            node: node.id,
            message,
        })?;
        dropped_warnings.extend(
            dropped_entries
                .into_iter()
                .map(|(rid, type_id)| (node.id, rid, type_id)),
        );
        if !table.is_empty() {
            tables.insert(node.id, table);
        }
    }
    dropped_warnings.sort_unstable();
    let warnings = dropped_warnings
        .into_iter()
        .map(|(node, rid, type_id)| {
            format!(
                "Node {node} dropped serialized reference RID {rid} because concrete type ID {type_id:#018x} is absent from the authoritative reference schema"
            )
        })
        .collect();
    Ok(PreparedReferenceTables { tables, warnings })
}

#[cfg(not(feature = "scripting"))]
fn reject_reference_tables_without_scripting(nodes: &[NodeData]) -> Result<(), NodeError> {
    if let Some(node) = nodes.iter().find(|node| !node.refs.is_empty()) {
        return Err(NodeError::ReferenceTable {
            node: node.id,
            message: "this build has no scripting support".to_string(),
        });
    }
    Ok(())
}

#[cfg(feature = "scripting")]
fn attach_reference_tables(
    world: &mut World,
    nodes: &[&NodeData],
    uuid_to_entity: &HashMap<Uuid, Entity>,
    tables: &mut HashMap<Uuid, ScriptReferenceTable>,
) -> Result<(), NodeError> {
    if tables.is_empty() {
        return Ok(());
    }
    ScriptReferenceTable::register(world);
    for node in nodes {
        let Some(mut table) = tables.remove(&node.id) else {
            continue;
        };
        let entity = spawned_entity(uuid_to_entity, node.id)?;
        table
            .bind_entity(entity)
            .map_err(|error| NodeError::ReferenceTable {
                node: node.id,
                message: error.to_string(),
            })?;
        world.add_component(entity, table);
    }
    Ok(())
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
    #[cfg(feature = "scripting")]
    let field_map = world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>();
    #[cfg(feature = "scripting")]
    let (expanded, metas) = match field_map {
        Some(field_map) => crate::node_instance::expand_all_instances_with_field_map(
            node_file, resolver, field_map,
        )?,
        None => {
            let expanded = crate::node_instance::expand_all_instances(node_file, resolver)?;
            // Only *managed* (C#) scripts need the compiled field map to expand.
            // Native (Rust) scripts carry schema-less TOML that is typed at attach
            // time from the plugin blob, so a C#-free project expands them fine.
            let has_managed_script = expanded.0.nodes.iter().any(|node| {
                node.scripts
                    .keys()
                    .any(|name| !crate::node_instance::is_native_script_name(name))
            });
            if has_managed_script {
                return Err(NodeError::ScriptFieldMapRequired);
            }
            expanded
        }
    };
    #[cfg(not(feature = "scripting"))]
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
    #[cfg(feature = "scripting")]
    let mut node_file = {
        let mut node_file = node_file;
        if let Some(field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        {
            crate::node_instance::canonicalize_node_file_script_aliases(&mut node_file, field_map)?;
        }
        node_file
    };
    #[cfg(not(feature = "scripting"))]
    let mut node_file = node_file;

    crate::policy::apply_node_load_policy(world, &mut node_file);

    #[cfg(feature = "scripting")]
    let prepared_reference_tables =
        prepare_reference_tables(world, registry, &mut node_file.nodes)?;
    #[cfg(feature = "scripting")]
    let mut reference_tables = prepared_reference_tables.tables;
    #[cfg(feature = "scripting")]
    let reference_warnings = prepared_reference_tables.warnings;
    #[cfg(not(feature = "scripting"))]
    reject_reference_tables_without_scripting(&node_file.nodes)?;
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
    #[cfg(feature = "scripting")]
    let mut warnings = reference_warnings;
    #[cfg(not(feature = "scripting"))]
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

        Name::register(world);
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
    #[cfg(feature = "scripting")]
    if let Err(err) =
        attach_reference_tables(world, &sorted_nodes, &uuid_to_entity, &mut reference_tables)
    {
        despawn_entities(world, &all_entities);
        return Err(err);
    }

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    #[cfg(feature = "scripting")]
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
                            pending.insert_authored(script_name.clone(), s.into_bytes());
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
                let enabled = script_table_enabled(script_table);
                let fields = script_fields_without_metadata(script_table);
                let bytes = if crate::node_instance::is_native_script_name(script_name) {
                    // Native (Rust) fields are staged as the same compact TLV the
                    // packer produces, so attach never parses TOML for them.
                    Some(acacia_scripting_core::field_tlv::encode_toml_table(&fields))
                } else {
                    match toml::to_string(&fields) {
                        Ok(s) => Some(s.into_bytes()),
                        Err(e) => {
                            warnings.push(format!(
                                "Failed to serialize script fields for {} on node {}: {}",
                                script_name, node.id, e
                            ));
                            None
                        }
                    }
                };
                if let Some(bytes) = bytes {
                    pending.insert_authored_with_enabled(script_name.clone(), bytes, enabled);
                }
            }
            if !pending.scripts.is_empty() {
                PendingScriptFields::register(world);
                world.add_component(entity, pending);
            }
        }
    }
    // Without the `scripting` feature there is nothing to stage script tables
    // into; surface the dropped data instead of silently discarding it.
    #[cfg(not(feature = "scripting"))]
    for node in &sorted_nodes {
        if !node.scripts.is_empty() {
            warnings.push(format!(
                "Node {} has script tables, but this build has no scripting support; scripts were ignored",
                node.id
            ));
        }
    }

    // Fifth pass: restore node instance metadata.
    match &instance_meta {
        // Expanded path: attach NodeInstance on each instance root and
        // NodeInstanceSource on every expanded member.
        Some(metas) => {
            if !metas.is_empty() {
                NodeInstance::register(world);
                NodeInstanceSource::register(world);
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
                    NodeInstance::register(world);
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
    #[cfg(feature = "scripting")]
    let mut node_file = {
        let mut node_file = node_file;
        if let Some(field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        {
            crate::node_instance::canonicalize_node_file_script_aliases(&mut node_file, field_map)?;
        }
        node_file
    };
    #[cfg(not(feature = "scripting"))]
    let mut node_file = node_file;

    crate::policy::apply_node_load_policy(world, &mut node_file);

    #[cfg(feature = "scripting")]
    let prepared_reference_tables =
        prepare_reference_tables(world, registry, &mut node_file.nodes)?;
    #[cfg(feature = "scripting")]
    let mut reference_tables = prepared_reference_tables.tables;
    #[cfg(feature = "scripting")]
    let reference_warnings = prepared_reference_tables.warnings;
    #[cfg(not(feature = "scripting"))]
    reject_reference_tables_without_scripting(&node_file.nodes)?;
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
    #[cfg(feature = "scripting")]
    let mut warnings = reference_warnings;
    #[cfg(not(feature = "scripting"))]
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

        Name::register(world);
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
        NodeInstanceSource::register(world);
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
    #[cfg(feature = "scripting")]
    let authoring_to_new: HashMap<Uuid, Uuid> = uuid_to_entity
        .iter()
        .filter_map(|(authoring_id, entity)| {
            world
                .get_entity_id(*entity)
                .map(|new_id| (*authoring_id, new_id))
        })
        .collect();

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    #[cfg(feature = "scripting")]
    if let Err(err) =
        attach_reference_tables(world, &sorted_nodes, &uuid_to_entity, &mut reference_tables)
    {
        despawn_entities(world, &all_entities);
        return Err(err);
    }

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    #[cfg(feature = "scripting")]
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
                            pending.insert_authored(script_name.clone(), s.into_bytes());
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
                let enabled = script_table_enabled(script_table);
                let mut value = toml::Value::Table(script_fields_without_metadata(script_table));
                remap_node_ref_fields(world, script_name, &mut value, &authoring_to_new);
                let bytes = if crate::node_instance::is_native_script_name(script_name) {
                    // Native (Rust) fields are staged as compact TLV; `value`
                    // stays a table across the (native-noop) ref remap.
                    value
                        .as_table()
                        .map(acacia_scripting_core::field_tlv::encode_toml_table)
                } else {
                    match toml::to_string(&value) {
                        Ok(s) => Some(s.into_bytes()),
                        Err(e) => {
                            warnings.push(format!(
                                "Failed to serialize script fields for {} on node {}: {}",
                                script_name, node.id, e
                            ));
                            None
                        }
                    }
                };
                if let Some(bytes) = bytes {
                    pending.insert_authored_with_enabled(script_name.clone(), bytes, enabled);
                }
            }
            if !pending.scripts.is_empty() {
                PendingScriptFields::register(world);
                world.add_component(entity, pending);
            }
        }
    }
    // Without the `scripting` feature there is nothing to stage script tables
    // into; surface the dropped data instead of silently discarding it.
    #[cfg(not(feature = "scripting"))]
    for node in &sorted_nodes {
        if !node.scripts.is_empty() {
            warnings.push(format!(
                "Node {} has script tables, but this build has no scripting support; scripts were ignored",
                node.id
            ));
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
/// would resolve to nothing. A ref may sit in a fixed field (a single UUID
/// string) or inside a dynamic collection — an `array`/`list` of node refs is a
/// TOML array of UUID strings. For every stored authoring UUID we look it up in
/// `authoring_to_new` and, when it names a node from this same asset, swap in the
/// new UUID. Refs to nodes outside this asset (absent from the map) and asset
/// refs ([`FIELD_TAG_ASSET_REF`], whose AssetId is stable) are left untouched. A
/// no-op when no field map is loaded or the script type is unknown.
#[cfg(feature = "scripting")]
fn remap_node_ref_fields(
    world: &World,
    script_name: &str,
    value: &mut toml::Value,
    authoring_to_new: &HashMap<Uuid, Uuid>,
) {
    use acacia_scripting_core::field_map::{
        remap_dynamic_node_refs, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    let Some(table) = value.as_table_mut() else {
        return;
    };

    let Some(field_map) = world.get_resource::<FieldMapResource>() else {
        return;
    };
    let Some(entry) = field_map.get_by_name(script_name) else {
        return;
    };

    // Fixed node/component-ref fields: a single UUID string.
    for field in &entry.fields {
        if field.type_tag != FIELD_TAG_NODE_REF {
            continue;
        }
        if let Some(value) = script_field_value_mut(table, &field.name) {
            remap_toml_node_ref(value, authoring_to_new);
        }
    }

    // Dynamic collections may carry direct node refs or refs inside flattened
    // aggregate roles. The field-map helper owns each collection's authored TOML
    // shape and leaves stable asset ids untouched.
    for field in &entry.dynamic_fields {
        let Some(value) = script_field_value_mut(table, &field.name) else {
            continue;
        };
        remap_dynamic_node_refs(value, field, |stored| {
            remap_authoring_uuid(stored, authoring_to_new)
        });
    }
}

#[cfg(feature = "scripting")]
fn script_field_value_mut<'a>(
    table: &'a mut toml::map::Map<String, toml::Value>,
    path: &str,
) -> Option<&'a mut toml::Value> {
    if table.contains_key(path) {
        return table.get_mut(path);
    }
    let (head, tail) = path.split_once('.')?;
    script_field_value_mut(table.get_mut(head)?.as_table_mut()?, tail)
}

#[cfg(feature = "scripting")]
fn remap_toml_node_ref(value: &mut toml::Value, authoring_to_new: &HashMap<Uuid, Uuid>) {
    let toml::Value::String(stored) = value else {
        return;
    };
    if let Some(remapped) = remap_authoring_uuid(stored, authoring_to_new) {
        *stored = remapped;
    }
}

/// Rewrite a single stored authoring-UUID string to the freshly-spawned NodeId
/// when it names a node from this asset, or `None` when the string is not a UUID
/// or the UUID targets a node outside the instantiated set.
#[cfg(feature = "scripting")]
fn remap_authoring_uuid(stored: &str, authoring_to_new: &HashMap<Uuid, Uuid>) -> Option<String> {
    let authoring_id = Uuid::parse_str(stored).ok()?;
    authoring_to_new
        .get(&authoring_id)
        .map(|new_id| new_id.to_string())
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
#[path = "load/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "load/proptest_tests.rs"]
mod proptest_tests;

#[cfg(test)]
#[path = "load/error_variant_tests.rs"]
mod error_variant_tests;
