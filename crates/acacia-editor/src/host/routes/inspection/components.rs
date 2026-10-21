use super::{
    args::component_type_arg,
    queries,
    schema::{component_descriptor, missing_component_manifest_response},
};
use crate::host::{command_response, string_arg};
use crate::session::{EditorSession, InspectorNodeAction};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

impl EditorSession {
    /// Delegates to the snapshot answer so the session surface and the
    /// snapshot-handle surface cannot return different schemas.
    pub(super) fn inspector_component_schemas_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        queries::component_schemas(&self.snapshot(), request)
    }

    pub(super) fn inspector_attachable_components_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        queries::attachable_components(&self.snapshot(), request)
    }

    pub(super) fn inspector_attach_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::AttachComponent(&component);
        command_response(self.act_on_node(&entity, action), None)
    }

    pub(super) fn inspector_remove_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::RemoveComponent(&component);
        command_response(self.act_on_node(&entity, action), None)
    }

    pub(super) fn inspector_component_name_arg(
        &self,
        request: &EditorHostRequest,
    ) -> Result<String, EditorHostResponse> {
        let component = component_type_arg(request)?;
        self.inspector_component_name(&component)
    }

    pub(super) fn inspector_component_name(
        &self,
        component: &str,
    ) -> Result<String, EditorHostResponse> {
        let snapshot = self.snapshot();
        if !snapshot.component_manifest_available {
            return Err(missing_component_manifest_response());
        }
        component_descriptor(&snapshot.component_descriptors, component)
            .map(|descriptor| descriptor.name.clone())
            .ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                )
            })
    }
}
