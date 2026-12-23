#[cfg(feature = "scripting")]
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::fs;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::path::Path;

use acacia_api_desc::{ComponentDescriptor, FieldDescriptor, FieldType};
use acacia_core::__private::collections::{HashMap, HashSet};
#[cfg(feature = "scripting")]
use acacia_ecs::World;
use uuid::Uuid;

#[cfg(any(feature = "scripting", feature = "authoring", all(test, feature = "std")))]
use crate::error::NodeError;
use crate::file::NodeData;

/// Rewrite node/component-ref UUIDs in a single script's field table so refs
/// that target nodes within this instantiated asset resolve to the freshly
/// spawned nodes.
///
/// Node and component refs serialize as a node's authoring NodeId (a UUID
/// string in the selected script host's reference metadata). After
/// instantiation every node has a *new* NodeId, so a stored authoring UUID
/// would resolve to nothing. A ref may sit in a fixed field (a single UUID
/// string) or inside a dynamic collection — an `array`/`list` of node refs is a
/// TOML array of UUID strings. For every stored authoring UUID we look it up in
/// `authoring_to_new` and, when it names a node from this same asset, swap in the
/// new UUID. Refs to nodes outside this asset (absent from the map) and asset
/// refs (whose AssetId is stable) are left untouched.
#[cfg(feature = "scripting")]
pub(super) fn remap_node_ref_fields(
    world: &World,
    node: Uuid,
    script_name: &str,
    value: &mut acacia_binary::Value,
    authoring_to_new: &HashMap<Uuid, Uuid>,
) -> Result<(), NodeError> {
    use acacia_script_fields::ScriptReferenceFieldRegistry;

    let table = value
        .as_table_mut()
        .expect("script reference remapping requires a field table");
    let registry =
        world
            .get_resource::<ScriptReferenceFieldRegistry>()
            .ok_or_else(|| NodeError::UnclaimedScriptFields {
                node,
                script: script_name.to_owned(),
            })?;
    registry
        .remap_node_references(script_name, table, |stored| {
            remap_authoring_uuid(stored, authoring_to_new)
        })
        .map_err(|_| NodeError::UnclaimedScriptFields {
            node,
            script: script_name.to_owned(),
        })
}

/// Rewrite a single stored authoring-UUID string to the freshly-spawned NodeId
/// when it names a node from this asset, or `None` when the string is not a UUID
/// or the UUID targets a node outside the instantiated set.
pub(super) fn remap_authoring_uuid(stored: &str, authoring_to_new: &HashMap<Uuid, Uuid>) -> Option<String> {
    let authoring_id = Uuid::parse_str(stored).ok()?;
    authoring_to_new.get(&authoring_id).map(|new_id| new_id.to_string())
}

/// Rewrite the node references in one component's `fields`, each stored under
/// the key `field_key` gives it: the id string of a node reference field, and
/// every id string of a node reference list. A reference that `remap` has no id
/// for names a node outside the remapped set and stays as authored.
pub(crate) fn remap_component_node_refs(
    descriptor: &ComponentDescriptor,
    fields: &mut acacia_binary::Table,
    field_key: impl Fn(&FieldDescriptor) -> String,
    remap: impl Fn(&str) -> Option<String>,
) {
    for field in descriptor.fields.iter().filter(|field| holds_node_refs(&field.ty)) {
        match fields.get_mut(&field_key(field)) {
            Some(acacia_binary::Value::String(stored)) => remap_stored_id(stored, &remap),
            Some(acacia_binary::Value::Array(items)) => {
                for item in items {
                    if let acacia_binary::Value::String(stored) = item {
                        remap_stored_id(stored, &remap);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether a field of type `ty` stores node ids: a node reference, or a list
/// of them.
fn holds_node_refs(ty: &FieldType) -> bool {
    match ty {
        FieldType::EntityRef => true,
        FieldType::Array { element } => **element == FieldType::EntityRef,
        _ => false,
    }
}

fn remap_stored_id(stored: &mut String, remap: &impl Fn(&str) -> Option<String>) {
    if let Some(new_id) = remap(stored.trim()) {
        *stored = new_id;
    }
}

/// Read a node file from disk.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn read_node_file(path: &Path) -> Result<String, NodeError> {
    let content = fs::read_to_string(path)?;
    Ok(content)
}

/// Sort nodes topologically: parents before children, siblings by order.
pub(crate) fn topological_sort(nodes: &[NodeData]) -> Vec<&NodeData> {
    bfs_index_order(nodes).into_iter().map(|index| &nodes[index]).collect()
}

/// Return the positions of nodes reached by a breadth-first parent/child walk.
pub(crate) fn bfs_index_order(nodes: &[NodeData]) -> Vec<usize> {
    let uuid_set: HashSet<Uuid> = nodes.iter().map(|node| node.id).collect();

    let mut roots = Vec::new();
    let mut children_map: HashMap<Uuid, Vec<usize>> = HashMap::new();

    for (index, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent_uuid) if uuid_set.contains(&parent_uuid) => {
                children_map.entry(parent_uuid).or_default().push(index);
            }
            _ => {
                roots.push(index);
            }
        }
    }

    // Sort siblings by order.
    roots.sort_by_key(|&index| nodes[index].order);
    for children in children_map.values_mut() {
        children.sort_by_key(|&index| nodes[index].order);
    }

    // BFS to produce topological order.
    let mut result = Vec::with_capacity(nodes.len());
    let mut queue = alloc::collections::VecDeque::new();

    for &root in &roots {
        queue.push_back(root);
    }

    while let Some(index) = queue.pop_front() {
        result.push(index);
        if let Some(children) = children_map.get(&nodes[index].id) {
            for &child in children {
                queue.push_back(child);
            }
        }
    }

    result
}
