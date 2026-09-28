use acacia_editor_protocol::{routes::InspectionRoute, EditorHostRequest, EditorHostResponse};

#[path = "inspection/args.rs"]
mod args;
#[path = "inspection/components.rs"]
mod components;
#[path = "inspection/queries.rs"]
mod queries;
#[path = "inspection/registry.rs"]
mod registry;
#[path = "inspection/schema.rs"]
mod schema;
#[path = "inspection/scripts.rs"]
mod scripts;
#[path = "inspection/values.rs"]
mod values;

pub(in crate::host) use queries::answer as answer_queries;

use crate::session::EditorSession;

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
        InspectionRoute::InspectionInspectorEditorRegistryRegister => {
            session.register_inspector_editor_route(request)
        }
        InspectionRoute::InspectionInspectorEditorRegistryGetRegisteredEditors => {
            session.registered_inspector_editors_route()
        }
    }
}
