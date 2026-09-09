//! The Graph authoring snapshot query, answered from a published snapshot.

use acacia_editor_protocol::routes::GraphRoute;
use acacia_editor_protocol::EditorHostResponse;

use crate::state::EditorPanelSnapshot;

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: GraphRoute,
) -> Option<EditorHostResponse> {
    match route {
        GraphRoute::Snapshot => Some(graph_snapshot(snapshot)),
        _ => None,
    }
}

/// The open Graph editing session, or null when no Graph is open.
///
/// The session publishes its Graph snapshot and node palette into the panel
/// snapshot, so this only has to shape them into the wire value.
#[cfg(feature = "editor-package-acacia-graph")]
pub(in crate::host) fn graph_snapshot(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    let Some(graph) = snapshot.graph_editor.clone() else {
        return EditorHostResponse::success(Some(acacia_editor_protocol::EditorHostValue::Null));
    };
    match crate::host::routes::graph::graph_snapshot_value(
        graph,
        snapshot.graph_node_create_options.clone(),
    ) {
        Ok(value) => EditorHostResponse::success(Some(value)),
        Err(response) => response,
    }
}

#[cfg(not(feature = "editor-package-acacia-graph"))]
pub(in crate::host) fn graph_snapshot(_snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::error(
        acacia_editor_protocol::EditorHostErrorKind::MissingRoute,
        "This editor build does not include engine package 'acacia-graph'.",
    )
}
