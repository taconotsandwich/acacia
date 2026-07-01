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
use schema::inspector_context_value;
use scripts::node_scripts_value;

use crate::host::{
    object, EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Inspection.Inspector.Inspect" => Some(host.inspector_inspect_route(request)),
        "Acacia.Editor.Inspection.Inspector.GetComponentSchemas" => {
            Some(host.inspector_component_schemas_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.GetAttachableComponents" => {
            Some(host.inspector_attachable_components_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.AttachComponent" => {
            Some(host.inspector_attach_component_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.RemoveComponent" => {
            Some(host.inspector_remove_component_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.GetAttachableScripts" => {
            Some(host.inspector_attachable_scripts_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.AttachScript" => {
            Some(host.inspector_attach_script_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.DetachScript" => {
            Some(host.inspector_detach_script_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.SetScriptEnabled" => {
            Some(host.inspector_set_script_enabled_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.GetValue" => {
            Some(host.inspector_get_value_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.SetValue" => {
            Some(host.inspector_set_value_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.ArrayEdit" => {
            Some(host.inspector_array_edit_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.ResetComponent" => {
            Some(host.inspector_reset_component_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.RevertProperty" => {
            Some(host.inspector_revert_property_route(request))
        }
        "Acacia.Editor.Inspection.Inspector.RevertAll" => {
            Some(host.inspector_revert_all_route(request))
        }
        "Acacia.Editor.Inspection.InspectorEditorRegistry.Register" => {
            Some(host.register_inspector_editor_route(request))
        }
        "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors" => {
            Some(host.registered_inspector_editors_route())
        }
        _ => None,
    }
}

impl EditorHost {
    fn inspector_inspect_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let targets = match node_targets_arg(request) {
            Ok(targets) => targets,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        for target in &targets {
            if !snapshot.nodes.iter().any(|node| node.id == *target) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Node '{target}' was not found."),
                );
            }
        }
        let mut context = self
            .service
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
                EditorHostValue::List(self.inspector_editor_registry.values().cloned().collect()),
            );
        }
        EditorHostResponse::success(Some(context))
    }
}
