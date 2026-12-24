//! The wire form of a [`NodeSnapshot`]. A caller never reads it: it hands
//! back the value a capture gave.

use std::collections::BTreeMap;

use acacia_editor_protocol::EditorHostValue;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::host::route_args::{host_integer, object_field};
use crate::state::{EditorStateError, NodeSnapshot};

use super::object;

/// Why a node snapshot has no wire value, or a wire value is no node
/// snapshot.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NodeSnapshotValueError {
    #[error("its nodes cannot be written to a node file: {0}")]
    Nodes(#[from] EditorStateError),
    #[error("its node file cannot be packed or read: {0}")]
    NodeFile(#[from] acacia_node::NodeError),
    #[error("it is not an object")]
    NotAnObject,
    #[error("its 'nodes' is not base64: {0}")]
    NotBase64(#[from] base64::DecodeError),
    #[error("its '{0}' is missing or malformed")]
    Member(&'static str),
    #[error("it does not hold one node with its subtree")]
    NotOneSubtree,
}

/// The value a capture answers with: the packed node file of the snapshot's
/// nodes, and beside it what a node file cannot say.
pub(crate) fn node_snapshot_value(snapshot: &NodeSnapshot) -> Result<EditorHostValue, NodeSnapshotValueError> {
    let packed = acacia_node::binary::write::write_binary(&snapshot.node_file()?)?;
    let parent = match &snapshot.root().parent_id {
        Some(parent) => parent.clone().into(),
        None => EditorHostValue::Null,
    };
    let indices = snapshot
        .indices()
        .iter()
        .map(|index| EditorHostValue::U64(u64::try_from(*index).unwrap_or(u64::MAX)))
        .collect();
    let sibling_orders = snapshot
        .sibling_orders()
        .iter()
        .map(|(id, order)| (id.clone(), EditorHostValue::I64(i64::from(*order))))
        .collect();
    Ok(object([
        ("nodes", BASE64.encode(packed).into()),
        ("parent", parent),
        ("indices", EditorHostValue::List(indices)),
        ("siblingOrders", EditorHostValue::Object(sibling_orders)),
    ]))
}

/// The snapshot `value` holds, as [`node_snapshot_value`] wrote it.
pub(crate) fn node_snapshot_from_value(value: &EditorHostValue) -> Result<NodeSnapshot, NodeSnapshotValueError> {
    let fields = object_field(value).ok_or(NodeSnapshotValueError::NotAnObject)?;
    let Some(EditorHostValue::String(nodes)) = fields.get("nodes") else {
        return Err(NodeSnapshotValueError::Member("nodes"));
    };
    let file = acacia_node::binary::read::read_binary(&BASE64.decode(nodes)?)?;
    // The reader checks the layout only: a node of the world needs the kind
    // and the parents the format requires.
    acacia_node::validate_node_file(&file)?;
    let parent = match fields.get("parent") {
        None | Some(EditorHostValue::Null) => None,
        Some(EditorHostValue::String(parent)) => Some(parent.clone()),
        Some(_) => return Err(NodeSnapshotValueError::Member("parent")),
    };
    let indices = match fields.get("indices") {
        Some(EditorHostValue::List(indices)) => indices.iter().map(host_integer::<usize>).collect(),
        _ => None,
    };
    let sibling_orders = match fields.get("siblingOrders") {
        Some(EditorHostValue::Object(orders)) => orders
            .iter()
            .map(|(id, order)| host_integer::<i32>(order).map(|order| (id.clone(), order)))
            .collect::<Option<BTreeMap<_, _>>>(),
        _ => None,
    };
    NodeSnapshot::from_node_file(
        file,
        parent,
        indices.ok_or(NodeSnapshotValueError::Member("indices"))?,
        sibling_orders.ok_or(NodeSnapshotValueError::Member("siblingOrders"))?,
    )
    .ok_or(NodeSnapshotValueError::NotOneSubtree)
}
