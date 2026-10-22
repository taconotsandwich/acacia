use acacia_editor_protocol::{
    routes::InspectionRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

#[path = "inspection/args.rs"]
mod args;
#[path = "inspection/components.rs"]
mod components;
#[path = "inspection/queries.rs"]
mod queries;
#[path = "inspection/schema.rs"]
mod schema;
#[path = "inspection/script_values.rs"]
mod script_values;
#[path = "inspection/scripts.rs"]
mod scripts;
#[path = "inspection/values.rs"]
mod values;

pub(in crate::host) use queries::answer as answer_queries;

use crate::session::{EditorCommandStatus, EditorSession};

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: InspectionRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        InspectionRoute::InspectionInspectorInspect => {
            queries::inspect(&session.snapshot(), request)
        }
        InspectionRoute::InspectionInspectorGetComponentSchemas => {
            session.inspector_component_schemas_route(request)
        }
        InspectionRoute::InspectionInspectorGetAttachableComponents => {
            session.inspector_attachable_components_route(request)
        }
        InspectionRoute::InspectionInspectorAttachComponent => {
            session.inspector_attach_component_route(request)
        }
        InspectionRoute::InspectionInspectorRemoveComponent => {
            session.inspector_remove_component_route(request)
        }
        InspectionRoute::InspectionInspectorGetAttachableScripts => {
            session.inspector_attachable_scripts_route(request)
        }
        InspectionRoute::InspectionInspectorAttachScript => {
            session.inspector_attach_script_route(request)
        }
        InspectionRoute::InspectionInspectorDetachScript => {
            session.inspector_detach_script_route(request)
        }
        InspectionRoute::InspectionInspectorSetSectionEnabled => {
            session.inspector_set_section_enabled_route(request)
        }
        InspectionRoute::InspectionInspectorGetValue => {
            queries::inspector_get_value(&session.snapshot(), request)
        }
        InspectionRoute::InspectionInspectorSetValue => session.inspector_set_value_route(request),
        InspectionRoute::InspectionInspectorArrayEdit => {
            session.inspector_array_edit_route(request)
        }
        InspectionRoute::InspectionInspectorResetComponent => {
            session.inspector_reset_component_route(request)
        }
        InspectionRoute::InspectionInspectorRevertProperty => {
            session.inspector_revert_property_route(request)
        }
        InspectionRoute::InspectionInspectorRevertAll => {
            session.inspector_revert_all_route(request)
        }
        InspectionRoute::SettingsSettingsPageValue => settings_page_value(session, request),
    }
}

/// Read one project-settings field, or set it first through the same
/// journaled edit the Inspector's settings rows make.
fn settings_page_value(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let field = match crate::host::string_arg(request, "field") {
        Ok(field) => field,
        Err(response) => return response,
    };
    let Some(current) = session.project_setting(&field) else {
        return EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("No project-settings field is named '{field}'."),
        );
    };
    let Some(value) = crate::host::optional_string_arg(request, "value") else {
        return EditorHostResponse::success(Some(EditorHostValue::String(current)));
    };
    let result = session.set_project_setting(&field, &value);
    let value = (result.status != EditorCommandStatus::Failed)
        .then(|| session.project_setting(&field))
        .flatten()
        .map(EditorHostValue::String);
    crate::host::command_response(result, value)
}
