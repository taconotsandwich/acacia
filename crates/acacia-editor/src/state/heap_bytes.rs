//! How many bytes the undo history keeps alive, estimated from the contents.
//! Collections count what they hold and not their spare room.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::size_of;
use std::sync::Arc;

use acacia_binary::Value;
use acacia_node::{NodeData, NodeFile, SerializedReferenceTable};

use super::command_state::{SelectionState, WorldState};
use super::{AssetEntry, InspectorField, Node};

/// The bytes a value holds outside itself.
pub(super) trait HeapBytes {
    fn heap_bytes(&self) -> usize;
}

impl HeapBytes for String {
    fn heap_bytes(&self) -> usize {
        self.len()
    }
}

impl HeapBytes for Arc<str> {
    fn heap_bytes(&self) -> usize {
        self.len()
    }
}

impl<T: HeapBytes> HeapBytes for Option<T> {
    fn heap_bytes(&self) -> usize {
        self.as_ref().map_or(0, T::heap_bytes)
    }
}

impl<T: HeapBytes> HeapBytes for Vec<T> {
    fn heap_bytes(&self) -> usize {
        self.iter().map(|value| size_of::<T>() + value.heap_bytes()).sum()
    }
}

impl<V: HeapBytes> HeapBytes for BTreeMap<String, V> {
    fn heap_bytes(&self) -> usize {
        self.iter()
            .map(|(key, value)| size_of::<(String, V)>() + key.len() + value.heap_bytes())
            .sum()
    }
}

impl<V: HeapBytes> HeapBytes for HashMap<String, V> {
    fn heap_bytes(&self) -> usize {
        self.iter()
            .map(|(key, value)| size_of::<(String, V)>() + key.len() + value.heap_bytes())
            .sum()
    }
}

impl HeapBytes for Value {
    fn heap_bytes(&self) -> usize {
        match self {
            Self::String(text) | Self::Datetime(text) => text.len(),
            Self::Integer(_) | Self::Float(_) | Self::Boolean(_) => 0,
            Self::Array(values) => values.heap_bytes(),
            Self::Table(table) => table.heap_bytes(),
        }
    }
}

impl HeapBytes for SerializedReferenceTable {
    fn heap_bytes(&self) -> usize {
        self.entries()
            .map(|(_, entry)| {
                size_of_val(entry)
                    + entry.fixed().len()
                    + entry
                        .dynamic()
                        .iter()
                        .map(|(name, bytes)| size_of::<(String, Vec<u8>)>() + name.len() + bytes.len())
                        .sum::<usize>()
            })
            .sum()
    }
}

impl HeapBytes for InspectorField {
    fn heap_bytes(&self) -> usize {
        self.group.len()
            + self.name.len()
            + self.value.len()
            + self.raw_value.len()
            + self.field_key.len()
            + self.component.len()
            + self.editor_kind.len()
            + self.enum_variants.heap_bytes()
            + self.option_values.heap_bytes()
            + self.revert_value.heap_bytes()
            + self.asset_type.heap_bytes()
    }
}

impl HeapBytes for Node {
    fn heap_bytes(&self) -> usize {
        self.id.len()
            + self.name.len()
            + self.parent_id.heap_bytes()
            + self.components.heap_bytes()
            + self.scripts.heap_bytes()
            + self.refs.heap_bytes()
            + self.instance.heap_bytes()
            + self.overrides.heap_bytes()
            + self.inspector_fields.heap_bytes()
    }
}

impl HeapBytes for NodeData {
    fn heap_bytes(&self) -> usize {
        self.name.len()
            + self.dimension.heap_bytes()
            + self.components.heap_bytes()
            + self.scripts.heap_bytes()
            + self.refs.heap_bytes()
            + self.instance.heap_bytes()
            + self.overrides.heap_bytes()
    }
}

impl HeapBytes for NodeFile {
    fn heap_bytes(&self) -> usize {
        self.header.name.len() + self.header.settings.extra.heap_bytes() + self.nodes.heap_bytes()
    }
}

impl HeapBytes for AssetEntry {
    fn heap_bytes(&self) -> usize {
        self.id.len()
            + self.name.len()
            + self.kind.len()
            + self.path.len()
            + self.labels.heap_bytes()
            + self.inspector_fields.heap_bytes()
            + self.import_action_sha256.len()
            + self.data_type_name.heap_bytes()
    }
}

impl HeapBytes for SelectionState {
    fn heap_bytes(&self) -> usize {
        self.node_id.len() + self.node_ids.heap_bytes() + self.asset_id.len()
    }
}

/// What an edit that turned `before` into `after` keeps alive: the larger of
/// each side's list with the nodes the other side does not share.
pub(super) fn changed_node_bytes(before: &WorldState, after: &WorldState) -> usize {
    if before.nodes.revision() == after.nodes.revision() {
        return 0;
    }
    side_bytes(&before.nodes, &after.nodes).max(side_bytes(&after.nodes, &before.nodes))
}

fn side_bytes(nodes: &[Arc<Node>], other: &[Arc<Node>]) -> usize {
    let shared: HashSet<*const Node> = other.iter().map(Arc::as_ptr).collect();
    size_of_val(nodes)
        + nodes
            .iter()
            .filter(|node| !shared.contains(&Arc::as_ptr(node)))
            .map(|node| size_of::<Node>() + node.heap_bytes())
            .sum::<usize>()
}
