use acacia_editor_protocol::{
    routes::InspectionRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
    EditorHostValue,
};

#[path = "inspection/args.rs"]
mod args;
#[path = "inspection/components.rs"]
mod components;
#[path = "inspection/registry.rs"]
mod registry;
#[path = "inspection/schema.rs"]
mod schema;
#[path = "inspection/scripts.rs"]
mod scripts;
#[path = "inspection/values.rs"]
mod values;

use args::node_targets_arg;
use registry::inspector_editor_descriptor_value;
use schema::inspector_context_value;
use scripts::node_scripts_value;

use crate::host::object;
use crate::session::EditorSession;

pub(in crate::host) fn dispatch(
    session: &mut EditorSession,
    route: InspectionRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        InspectionRoute::InspectionInspectorInspect => inspector_inspect_route(session, request),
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
        InspectionRoute::InspectionInspectorSetScriptEnabled => {
            session.inspector_set_script_enabled_route(request)
        }
        InspectionRoute::InspectionInspectorGetValue => session.inspector_get_value_route(request),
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

fn inspector_inspect_route(
    session: &EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let targets = match node_targets_arg(request) {
        Ok(targets) => targets,
        Err(response) => return response,
    };
    let snapshot = session.snapshot();
    for target in &targets {
        if !snapshot.nodes.iter().any(|node| node.id == *target) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{target}' was not found."),
            );
        }
    }
    let mut context = session
        .component_manifest()
        .map(|manifest| inspector_context_value(&snapshot, manifest, &targets))
        .unwrap_or_else(|| {
            object([
                (
                    "nodes",
                    EditorHostValue::List(
                        targets
                            .iter()
                            .cloned()
                            .map(EditorHostValue::String)
                            .collect(),
                    ),
                ),
                ("components", EditorHostValue::List(Vec::new())),
            ])
        });
    // Attached C# scripts live in a separate table from native components;
    // surface them so an agent can read back what AttachScript wrote.
    if let EditorHostValue::Object(ref mut fields) = context {
        fields.insert(
            "scripts".to_string(),
            node_scripts_value(&snapshot, &targets),
        );
        // Surface any registered custom inspector editors (OnInspectorGUI) so
        // the UI can render one in place of the generated fields for a
        // matching component. Each editor carries its target
        // `componentType.stableId`; the per-component schema this route
        // returns carries the same id, so the UI matches them up. Previously
        // the registry was only readable via GetRegisteredEditors and never
        // reached the inspector path.
        fields.insert(
            "customEditors".to_string(),
            EditorHostValue::List(
                session
                    .inspector_editors()
                    .into_iter()
                    .map(inspector_editor_descriptor_value)
                    .collect(),
            ),
        );
    }
    EditorHostResponse::success(Some(context))
}
