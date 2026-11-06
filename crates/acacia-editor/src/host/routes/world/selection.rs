use crate::host::{command_response, queries::world as snapshot_queries};
use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    /// Delegates to the snapshot answer so the session surface and the
    /// snapshot-handle surface cannot report different selections.
    pub(super) fn selection_nodes_route(&mut self) -> EditorHostResponse {
        snapshot_queries::selection_nodes(&self.snapshot())
    }

    pub(super) fn selection_active_route(&mut self) -> EditorHostResponse {
        snapshot_queries::selection_active(&self.snapshot())
    }

    pub(super) fn set_selection_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let nodes = match (
            request.arguments.get("node"),
            request.arguments.get("nodes"),
        ) {
            (Some(_), Some(_)) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "Selection.Set accepts either 'node' or 'nodes', not both.",
                );
            }
            (Some(EditorHostValue::String(node)), None) if !node.is_empty() => {
                vec![node.clone()]
            }
            (Some(_), None) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "Selection.Set 'node' must be a non-empty string.",
                );
            }
            (None, Some(EditorHostValue::List(nodes))) => {
                let Some(nodes) = nodes
                    .iter()
                    .map(|node| node.as_str().filter(|node| !node.is_empty()))
                    .collect::<Option<Vec<_>>>()
                else {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        "Selection.Set 'nodes' must contain only non-empty strings.",
                    );
                };
                nodes.into_iter().map(str::to_string).collect()
            }
            (None, Some(_)) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "Selection.Set 'nodes' must be a list of non-empty strings.",
                );
            }
            (None, None) => Vec::new(),
        };
        match nodes.as_slice() {
            [] => EditorHostResponse::success(None),
            [one] => command_response(self.select_node(one), None),
            many => command_response(self.select_nodes(many), None),
        }
    }

    pub(super) fn clear_selection_route(&mut self) -> EditorHostResponse {
        command_response(self.clear_selection(), None)
    }
}
