use crate::host::{command_response, string_arg};
use crate::play::LiveNodeEdit;
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse};

impl EditorSession {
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
        self.select_node(&entity);
        let result = self.acting_on_game(
            &entity,
            Some(LiveNodeEdit::ComponentFields(component.clone())),
            |session| session.set_selected_node_component_field(&component, &field, &value),
        );
        command_response(result, None)
    }

    pub(super) fn set_script_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match string_arg(request, "scriptName") {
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
        self.select_node(&entity);
        let result = self.acting_on_game(&entity, Some(LiveNodeEdit::Scripts), |session| {
            session.set_selected_node_script_field(&script, &field, &value)
        });
        command_response(result, None)
    }
}
