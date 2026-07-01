use crate::host::{
    command_response, string_arg, EditorHost, EditorHostRequest, EditorHostResponse,
};

impl EditorHost {
    pub(super) fn set_component_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match string_arg(request, "component") {
            Ok(component) => component,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_component_field(&component, &field, &value),
            None,
        )
    }

    pub(super) fn set_script_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match string_arg(request, "script") {
            Ok(script) => script,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_script_field(&script, &field, &value),
            None,
        )
    }
}
