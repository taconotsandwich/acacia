use acacia_core::__private::collections::{HashMap, HashSet};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::fs;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::path::Path;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use acacia_api_desc::DescriptorKey;
use acacia_core::{AssetId, Entity};
use acacia_ecs::tags::Name;
use acacia_ecs::World;
#[cfg(all(test, feature = "std", feature = "dimension-3d"))]
use glam::{Quat, Vec3};
use uuid::Uuid;

#[cfg(feature = "scripting")]
use acacia_scripting_core::PendingScriptFields;
#[cfg(feature = "managed-scripting")]
use acacia_scripting_core::ScriptReferenceTable;

use crate::error::NodeError;
use crate::file::validate_component_table_metadata;
#[cfg(all(test, feature = "std", feature = "dimension-3d"))]
use crate::file::TransformData3D;
use crate::file::{
    decode_component_fields, try_decode_component_payload, DecodedComponentPayload, NodeData,
    NodeFile,
};
#[cfg(feature = "scripting")]
use crate::file::{component_fields_without_metadata, component_table_enabled};
use crate::instance::{NodeInstance, NodeInstanceSource};
use crate::plugin::NodeDimension;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

/// Extract the node UUID from a TOML string without fully parsing or loading it.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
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
    /// Non-fatal problems found while loading. Also written to stderr.
    pub warnings: Vec<String>,
}

/// Result of instantiating a node with fresh runtime IDs while retaining source-node mapping.
#[derive(Debug)]
pub struct NodeInstantiationResult {
    pub load: NodeLoadResult,
    pub source_entities: HashMap<Uuid, Entity>,
}

/// Placement, source tracking, and optional preallocated identities for one instance.
#[derive(Default)]
pub struct NodeInstantiationOptions<'a> {
    pub asset_id: Option<AssetId>,
    pub root_placement: Option<NodeRootPlacement>,
    pub source_path: Option<&'a str>,
    /// A complete source-node map. Every value must be a distinct, live reservation.
    /// Validation errors leave it unchanged; materialization errors retire the instance.
    pub targets: Option<&'a HashMap<Uuid, Entity>>,
}

fn validate_instantiation_targets(
    world: &World,
    nodes: &[NodeData],
    targets: &HashMap<Uuid, Entity>,
) -> Result<(), NodeError> {
    if targets.len() != nodes.len()
        || nodes.iter().any(|node| !targets.contains_key(&node.id))
        || targets.values().copied().collect::<HashSet<_>>().len() != targets.len()
    {
        return Err(NodeError::InvalidInstantiationTargets);
    }
    for entity in targets.values() {
        if !world.is_reserved_entity(*entity) {
            return Err(NodeError::InvalidInstantiationTarget(*entity));
        }
    }
    Ok(())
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

#[cfg(feature = "managed-scripting")]
pub fn materialize_node_reference_table(
    node: &NodeData,
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
    registry: &NodeComponentRegistry,
) -> Result<Option<ScriptReferenceTable>, NodeError> {
    let table = node
        .refs
        .materialize(field_map.reference_schema())
        .map_err(|error| NodeError::ReferenceTable {
            node: node.id,
            message: error.to_string(),
        })?;
    let table = crate::reference_persistence::sweep_unreachable_node_references(
        node, field_map, registry, table,
    )
    .map_err(|message| NodeError::ReferenceTable {
        node: node.id,
        message,
    })?;
    Ok((!table.is_empty()).then_some(table))
}

#[cfg(feature = "managed-scripting")]
fn prepare_reference_tables(
    world: &World,
    registry: &NodeComponentRegistry,
    nodes: &mut [NodeData],
) -> Result<HashMap<Uuid, ScriptReferenceTable>, NodeError> {
    let field_map = match world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
    {
        Some(field_map) => field_map,
        None => {
            let Some(node) = nodes.iter().find(|node| !node.refs.is_empty()) else {
                return Ok(HashMap::new());
            };
            return Err(NodeError::ReferenceFieldMapRequired { node: node.id });
        }
    };
    let schema = field_map.reference_schema();
    let mut tables = HashMap::new();
    for node in nodes {
        if node.refs.is_empty() {
            continue;
        }
        let table =
            node.refs
                .materialize(schema.clone())
                .map_err(|error| NodeError::ReferenceTable {
                    node: node.id,
                    message: error.to_string(),
                })?;
        let table = crate::reference_persistence::sweep_unreachable_node_references(
            node, &field_map, registry, table,
        )
        .map_err(|message| NodeError::ReferenceTable {
            node: node.id,
            message,
        })?;
        if !table.is_empty() {
            tables.insert(node.id, table);
        }
    }
    Ok(tables)
}

#[cfg(not(feature = "managed-scripting"))]
fn reject_reference_tables_without_scripting(nodes: &[NodeData]) -> Result<(), NodeError> {
    if let Some(node) = nodes.iter().find(|node| !node.refs.is_empty()) {
        return Err(NodeError::ReferenceTable {
            node: node.id,
            message: "this build has no managed scripting support".to_string(),
        });
    }
    Ok(())
}

#[cfg(feature = "managed-scripting")]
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

fn validate_script_tables(nodes: &[NodeData]) -> Result<(), NodeError> {
    for node in nodes {
        for (script, value) in &node.scripts {
            let Some(table) = value.as_table() else {
                return Err(NodeError::InvalidScriptFields {
                    node: node.id,
                    script: script.clone(),
                });
            };
            validate_component_table_metadata(table).map_err(|message| {
                NodeError::InvalidScriptMetadata {
                    node: node.id,
                    script: script.clone(),
                    message: message.to_string(),
                }
            })?;
            reject_unclaimed_script_fields(node.id, script)?;
        }
    }
    Ok(())
}

/// Reject a node that carries script field tables when scripting support is not
/// compiled in. With scripting enabled this is a no-op.
#[cfg(not(feature = "scripting"))]
fn reject_unclaimed_script_fields(node: Uuid, script: &str) -> Result<(), NodeError> {
    Err(NodeError::UnclaimedScriptFields {
        node,
        script: script.to_string(),
    })
}

#[cfg(feature = "scripting")]
fn reject_unclaimed_script_fields(_node: Uuid, _script: &str) -> Result<(), NodeError> {
    Ok(())
}

/// Report every authored *managed* script that no selected script host owns.
///
/// Unlike an unknown component, a missing script never fails the load: the
/// authored fields stay staged so routing succeeds once the script is rebuilt
/// or restored. Native (`::`) names route through their own manifest and are
/// left to the runtime's unrouted-script diagnostic. Without the reference
/// registry in the world there is no oracle to check against.
#[cfg(feature = "scripting")]
fn missing_managed_script_warnings(world: &World, nodes: &[NodeData]) -> Vec<String> {
    let Some(references) =
        world.get_resource::<acacia_scripting_core::ScriptReferenceFieldRegistry>()
    else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    for node in nodes {
        for script in node.scripts.keys() {
            if crate::node_instance::is_native_script_name(script)
                || references.contains_script(script)
            {
                continue;
            }
            warnings.push(format!(
                "node '{}' ({}) authors script '{}', which no selected script host owns; \
                 its authored fields are kept for a later attach",
                node.name, node.id, script
            ));
        }
    }
    warnings
}

/// Pre-parse pass: walk the raw TOML for `[[node]]` entries that explicitly
/// declare both `[node.transform_3d]` and `[node.transform_2d]` (rejected as
/// [`NodeError::ConflictingTransforms`]). Runs before the typed parse so the
/// conflict-detection logic doesn't depend on serde resolution.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn detect_transform_conflicts(toml_str: &str) -> Result<(), NodeError> {
    let raw: acacia_binary::Value = toml::from_str(toml_str)?;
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

/// Walk the raw TOML and collect the node ids that explicitly author a
/// `[node.transform_3d]` table. The typed `NodeData::transform_3d` field always
/// deserializes (serde default = identity), so it cannot distinguish "absent"
/// from "explicit identity"; dimension/transform disagreement detection needs
/// the explicit-presence signal, which only the raw text carries. Mirrors the
/// approach of [`detect_transform_conflicts`].
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn explicit_transform_3d_ids(toml_str: &str) -> HashSet<Uuid> {
    let mut ids = HashSet::new();
    let Ok(raw) = toml::from_str::<acacia_binary::Value>(toml_str) else {
        return ids;
    };
    let Some(nodes) = raw.get("node").and_then(acacia_binary::Value::as_array) else {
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
            .and_then(acacia_binary::Value::as_str)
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
/// node. Every format version other than 1 is rejected.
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
    require_node_format(version)?;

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
    #[cfg(feature = "dimension-3d")]
    let explicit_3d: HashSet<Uuid> = node_file
        .nodes
        .iter()
        .filter(|n| n.transform_3d.is_some())
        .map(|n| n.id)
        .collect();
    #[cfg(not(feature = "dimension-3d"))]
    let explicit_3d = HashSet::new();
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
/// Resolve an added node's dimension under the node-format rules. The
/// explicit-`transform_3d` signal is reconstructed from the typed field,
/// matching [`resolve_typed_node_dimensions`].
pub(crate) fn resolve_added_node_dimension(node: &NodeData) -> Result<NodeDimension, NodeError> {
    #[cfg(feature = "dimension-3d")]
    let has_explicit_3d = node.transform_3d.is_some();
    #[cfg(not(feature = "dimension-3d"))]
    let has_explicit_3d = false;
    resolve_dimension(node, has_explicit_3d)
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

    #[cfg(not(feature = "dimension-2d"))]
    if dimension == NodeDimension::D2 {
        return Err(NodeError::UnavailableDimension {
            node: node.id,
            dimension: "2d",
        });
    }
    #[cfg(not(feature = "dimension-3d"))]
    if dimension == NodeDimension::D3 {
        return Err(NodeError::UnavailableDimension {
            node: node.id,
            dimension: "3d",
        });
    }

    // The marker is authoritative, but a file whose transform tables contradict
    // it is malformed and must fail loudly rather than silently honoring one
    // side. `detect_transform_conflicts` already rejected both-tables-present.
    #[cfg(feature = "dimension-2d")]
    let has_2d = node.transform_2d.is_some();
    #[cfg(not(feature = "dimension-2d"))]
    let has_2d = false;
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

/// Apply the strict hierarchy rules using the resolved per-node dimensions:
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
