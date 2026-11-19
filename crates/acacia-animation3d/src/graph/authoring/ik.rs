//! Authoring of the inverse kinematics nodes: the fields each kind has, how an
//! edit changes a node, what makes a configuration invalid, and the pose it
//! solves to. All of it reads a document and returns values, so an editor only
//! has to show them.

use acacia_core::AssetId;
use acacia_graph::{GraphDocument, GraphNode};

use super::document::skeleton_id;
use super::keys::AnimationGraphDescriptorKeys as Keys;

mod check;
mod fields;
mod form;
mod solve;

use super::schema::node_kind;

pub use check::{IkIssue, ik_issues};
pub use form::{IkEdit, IkPropertyEdit, IkRow, IkRowKind, ik_edit, ik_rows};
pub use solve::{IkHandle, IkSolve, ik_solve};

/// Whether `node` is one of the inverse kinematics kinds.
pub fn is_ik_node(node: &GraphNode) -> bool {
    matches!(
        node.kind.key.as_str(),
        Keys::NODE_IK_TWO_BONE
            | Keys::NODE_IK_CHAIN
            | Keys::NODE_LOOK_AT
            | Keys::NODE_FOOT_PLACEMENT
            | Keys::NODE_FULL_BODY_IK
    )
}

/// The name `node`'s kind goes by.
pub fn ik_title(node: &GraphNode) -> String {
    node_kind(node.kind.key.as_str())
        .map_or_else(|| node.kind.key.to_string(), |kind| kind.title.clone())
}

/// What a solve outside any world cannot show of `node`.
pub fn ik_preview_limit(node: &GraphNode) -> Option<&'static str> {
    (node.kind.key.as_str() == Keys::NODE_FOOT_PLACEMENT).then_some(
        "Foot placement finds the ground through a physics world, and this preview has none: \
         the pose stays at rest here.",
    )
}

/// The skeleton the document's settings name, if they name one. A graph may
/// leave it nil to bind to whichever animator plays it, but that names no bones
/// to author against.
pub fn ik_skeleton(document: &GraphDocument) -> Option<AssetId> {
    skeleton_id(document)
        .ok()
        .filter(|skeleton| *skeleton != AssetId::NIL)
}
