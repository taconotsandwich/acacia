use super::args::inspector_editor_descriptor_arg;
use crate::{
    host::{command_response, object},
    session::{EditorCommandResult, EditorSession, InspectorEditorDescriptor},
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

impl EditorSession {
    pub(super) fn register_inspector_editor_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let descriptor = match inspector_editor_descriptor_arg(request) {
            Ok(descriptor) => descriptor,
            Err(response) => return response,
        };
        self.register_inspector_editor(descriptor);
        command_response(
            EditorCommandResult::succeeded(
                "Inspector editor registered.",
                "inspector",
                vec![crate::session::EditorRefreshHint::Inspector],
            ),
            None,
        )
    }

    pub(super) fn registered_inspector_editors_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(EditorHostValue::List(
            self.inspector_editors()
                .into_iter()
                .map(inspector_editor_descriptor_value)
                .collect(),
        )))
    }
}

pub(super) fn inspector_editor_descriptor_value(
    descriptor: InspectorEditorDescriptor,
) -> EditorHostValue {
    object([
        ("id", descriptor.id.into()),
        (
            "componentType",
            object([
                ("stableId", descriptor.component_type.clone().into()),
                ("displayName", descriptor.component_type.into()),
            ]),
        ),
        ("displayName", descriptor.display_name.into()),
        ("priority", EditorHostValue::I64(descriptor.priority)),
    ])
}
