use crate::host::{EditorHost, EditorHostRequest, EditorHostResponse};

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
