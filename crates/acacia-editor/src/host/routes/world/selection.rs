use crate::host::command_response;
use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    pub(super) fn selection_nodes_route(&mut self) -> EditorHostResponse {
        let selected = self.snapshot().selected_node_ids;
        EditorHostResponse::success(Some(EditorHostValue::List(
            selected.into_iter().map(EditorHostValue::String).collect(),
        )))
    }

    pub(super) fn selection_active_route(&mut self) -> EditorHostResponse {
        let selected = self.snapshot().selected_node_id;
        EditorHostResponse::success(Some(if selected.is_empty() {
            EditorHostValue::Null
        } else {
            selected.into()
        }))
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
                )
            }
            (Some(EditorHostValue::String(node)), None) if !node.is_empty() => {
                vec![node.clone()]
            }
            (Some(_), None) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "Selection.Set 'node' must be a non-empty string.",
                )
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
                )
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
