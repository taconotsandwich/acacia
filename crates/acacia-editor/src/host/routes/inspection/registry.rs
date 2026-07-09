use super::args::inspector_editor_descriptor_arg;
use crate::{
    host::{
        command_response, object_string_field, EditorHost, EditorHostErrorKind, EditorHostRequest,
        EditorHostResponse, EditorHostValue,
    },
    service::EditorCommandResult,
};

impl EditorHost {
    pub(super) fn register_inspector_editor_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let descriptor = match inspector_editor_descriptor_arg(request) {
            Ok(descriptor) => descriptor,
            Err(response) => return response,
        };
        let EditorHostValue::Object(fields) = &descriptor else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Inspector editor descriptor was not an object.",
            );
        };
        let id =
            object_string_field(fields, "id").unwrap_or_else(|| "inspector-editor".to_string());
        self.inspector_editor_registry.insert(id, descriptor);
        command_response(
            EditorCommandResult::succeeded(
                "Inspector editor registered.",
                "inspector",
                vec![crate::service::EditorRefreshHint::Inspector],
            ),
            None,
        )
    }

    pub(super) fn registered_inspector_editors_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(EditorHostValue::List(
            self.inspector_editor_registry.values().cloned().collect(),
        )))
    }
}
