use crate::host::{
    command_response, optional_string_arg, EditorHost, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

impl EditorHost {
    pub(super) fn selection_nodes_route(&mut self) -> EditorHostResponse {
        let selected = self.service.snapshot().selected_node_ids;
        EditorHostResponse::success(Some(EditorHostValue::List(
            selected.into_iter().map(EditorHostValue::String).collect(),
        )))
    }

    pub(super) fn selection_active_route(&mut self) -> EditorHostResponse {
        let selected = self.service.snapshot().selected_node_id;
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
        let nodes: Vec<String> = match request.arguments.get("nodes") {
            Some(EditorHostValue::List(values)) => values
                .iter()
                .filter_map(EditorHostValue::as_str)
                .map(str::to_string)
                .filter(|id| !id.is_empty())
                .collect(),
            _ => optional_string_arg(request, "node")
                .filter(|id| !id.is_empty())
                .into_iter()
                .collect(),
        };
        match nodes.as_slice() {
            [] => EditorHostResponse::success(None),
            [one] => command_response(self.service.select_node(one), None),
            many => command_response(self.service.select_nodes(many), None),
        }
    }

    pub(super) fn clear_selection_route(&mut self) -> EditorHostResponse {
        command_response(self.service.clear_selection(), None)
    }
}
