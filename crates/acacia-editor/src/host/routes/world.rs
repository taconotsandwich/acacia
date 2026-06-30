use crate::host::{
    command_response, string_arg, world_node_value_with_children, EditorHost, EditorHostRequest,
    EditorHostResponse, EditorHostValue, WorldNodeCommand,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.World.Selection.Nodes" => {
            let selected = host.service.snapshot().selected_node_ids;
            Some(EditorHostResponse::success(Some(EditorHostValue::List(
                selected.into_iter().map(EditorHostValue::String).collect(),
            ))))
        }
        "Acacia.Editor.World.Selection.Active" => {
            let selected = host.service.snapshot().selected_node_id;
            Some(EditorHostResponse::success(Some(if selected.is_empty() {
                EditorHostValue::Null
            } else {
                selected.into()
            })))
        }
        "Acacia.Editor.World.Selection.Set" => Some(host.set_selection_route(request)),
        "Acacia.Editor.World.Selection.Clear" => {
            Some(command_response(host.service.clear_selection(), None))
        }
        "Acacia.Editor.World.WorldNodes.GetRootNodes" => {
            let snapshot = host.service.snapshot();
            let roots = snapshot
                .nodes
                .iter()
                .filter(|node| node.parent_id.is_none())
                .cloned()
                .map(|node| world_node_value_with_children(&snapshot, node))
                .collect::<Vec<_>>();
            Some(EditorHostResponse::success(Some(EditorHostValue::List(
                roots,
            ))))
        }
        "Acacia.Editor.World.WorldNodes.GetChildren" => Some(host.world_children_route(request)),
        "Acacia.Editor.World.WorldNodes.GetNode" => Some(host.world_node_route(request)),
        "Acacia.Editor.World.WorldNodes.Rename" => Some(host.rename_world_node_route(request)),
        "Acacia.Editor.World.WorldNodes.CreateNode" => Some(host.create_world_node_route(request)),
        "Acacia.Editor.World.WorldNodes.Duplicate" => {
            Some(host.world_node_command_route(request, WorldNodeCommand::Duplicate))
        }
        "Acacia.Editor.World.WorldNodes.Delete" => {
            Some(host.world_node_command_route(request, WorldNodeCommand::Delete))
        }
        "Acacia.Editor.World.WorldNodes.Reparent" => Some(host.reparent_node_route(request)),
        "Acacia.Editor.World.WorldNodes.Reorder" => Some(host.reorder_node_route(request)),
        "Acacia.Editor.World.WorldNodes.SetEnabled" => Some(host.set_node_active_route(request)),
        "Acacia.Editor.World.WorldNodes.GetTransform2D" => {
            Some(host.node_transform_2d_route(request))
        }
        "Acacia.Editor.World.WorldNodes.SetTransform2D" => {
            Some(host.set_node_transform_2d_route(request))
        }
        "Acacia.Editor.World.WorldNodes.GetTransform3D" => {
            Some(host.node_transform_3d_route(request))
        }
        "Acacia.Editor.World.WorldNodes.SetTransform3D" => {
            Some(host.set_node_transform_3d_route(request))
        }
        "Acacia.Editor.World.WorldNodes.FindByName" => {
            let name = match string_arg(request, "name") {
                Ok(name) => name,
                Err(response) => return Some(response),
            };
            let value = host
                .service
                .snapshot()
                .nodes
                .into_iter()
                .find(|node| node.name == name)
                .map(|node| node.id.into())
                .unwrap_or(EditorHostValue::Null);
            Some(EditorHostResponse::success(Some(value)))
        }
        "Acacia.Editor.World.NodeAssets.Instantiate" => {
            Some(host.node_asset_instantiate_route(request))
        }
        "Acacia.Editor.World.NodeAssets.CreateNodeAsset" => {
            Some(host.node_asset_create_route(request))
        }
        "Acacia.Editor.World.WorldInspector.SetComponentField" => {
            Some(host.set_component_field_route(request))
        }
        "Acacia.Editor.World.WorldInspector.SetScriptField" => {
            Some(host.set_script_field_route(request))
        }
        _ => None,
    }
}
