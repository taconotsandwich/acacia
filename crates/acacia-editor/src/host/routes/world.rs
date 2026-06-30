use acacia_node::Transform2DData;

use crate::{
    host::{
        bool_arg, command_response, f32_arg, i32_arg, object, object_field, object_string_field,
        optional_string_arg, quat_arg, string_arg, vec2_arg, vec3_arg,
        world_node_value_with_children, EditorHost, EditorHostErrorKind, EditorHostRequest,
        EditorHostResponse, EditorHostValue,
    },
    service::EditorCommandStatus,
    state::{NewNodeParent, NodeDimension},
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

#[derive(Clone, Copy)]
enum WorldNodeCommand {
    Duplicate,
    Delete,
}

impl EditorHost {
    fn rename_world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        self.service.select_node(&node_id);
        command_response(self.service.rename_selected_node(&name), None)
    }

    fn create_world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(options) = request.arguments.get("options").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires options.dimension: expected 'general', '2d', or '3d'.",
                    request.api
                ),
            );
        };
        let name = object_string_field(options, "name");
        let parent = object_string_field(options, "parent");
        let transform_fields = options.get("transform").and_then(object_field);
        let transform = if transform_fields.is_some() {
            let position = match vec3_arg(request, transform_fields, "position") {
                Ok(value) => value,
                Err(response) => return response,
            };
            let rotation = match quat_arg(request, transform_fields, "rotation") {
                Ok(value) => value,
                Err(response) => return response,
            };
            let scale = match vec3_arg(request, transform_fields, "scale") {
                Ok(value) => value,
                Err(response) => return response,
            };
            Some((position, rotation, scale))
        } else {
            None
        };
        // `dimension` is required and pins the new node's kind using the same
        // wire vocabulary as the file format ("general" | "2d" | "3d"). An
        // omitted or unrecognized value is a clean argument error.
        let dimension = match object_string_field(options, "dimension") {
            Some(key) => match NodeDimension::from_serialized_key(&key) {
                Some(dimension) => dimension,
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' received an unknown dimension '{key}'; \
                             expected 'general', '2d', or '3d'.",
                            request.api
                        ),
                    );
                }
            },
            None => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires options.dimension: expected 'general', '2d', or '3d'.",
                        request.api
                    ),
                );
            }
        };
        // The protocol is deterministic: an omitted (or null) `parent` always
        // creates at the top level of the open node file, never under the current
        // editor selection. Only a non-empty id nests the new node. (The in-process
        // GUI shell keeps its create-under-selection behavior by calling the
        // service directly with `NewNodeParent::SelectionOrTopLevel`.)
        let parent = match parent.as_deref() {
            Some(parent_id) if !parent_id.is_empty() => NewNodeParent::Under(parent_id),
            _ => NewNodeParent::TopLevel,
        };
        let (result, node_id) =
            self.service
                .create_node_with_options(name.as_deref(), parent, transform, dimension);
        command_response(result, node_id.map(EditorHostValue::String))
    }

    fn world_node_command_route(
        &mut self,
        request: &EditorHostRequest,
        command: WorldNodeCommand,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        self.service.select_node(&node_id);
        let result = match command {
            WorldNodeCommand::Duplicate => self.service.duplicate_selected_node(),
            WorldNodeCommand::Delete => self.service.delete_selected_node(),
        };
        let value = (matches!(command, WorldNodeCommand::Duplicate)
            && result.status != EditorCommandStatus::Failed)
            .then(|| self.service.snapshot().selected_node_id)
            .filter(|id| !id.is_empty())
            .map(EditorHostValue::String);
        command_response(result, value)
    }

    fn reparent_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let child_id = match string_arg(request, "node") {
            Ok(child_id) => child_id,
            Err(response) => return response,
        };
        let new_parent_id = optional_string_arg(request, "newParent");
        command_response(
            self.service
                .reparent_node(&child_id, new_parent_id.as_deref()),
            None,
        )
    }

    fn reorder_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let sibling_index = match i32_arg(request, "siblingIndex") {
            Ok(sibling_index) => sibling_index,
            Err(response) => return response,
        };
        command_response(self.service.reorder_node(&node_id, sibling_index), None)
    }

    fn world_children_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        if !snapshot.nodes.iter().any(|node| node.id == node_id) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        }
        let children = snapshot
            .nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(node_id.as_str()))
            .cloned()
            .map(|node| world_node_value_with_children(&snapshot, node))
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(children)))
    }

    fn world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .cloned()
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(world_node_value_with_children(&snapshot, node)))
    }

    fn node_transform_2d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(node) = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        if node.dimension != NodeDimension::D2 {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                match node.dimension {
                    NodeDimension::General => {
                        "a general node has no transform of any kind".to_string()
                    }
                    NodeDimension::D3 => "3D nodes must be read through GetTransform3D".to_string(),
                    NodeDimension::D2 => unreachable!(),
                },
            );
        }
        let transform = node.transform_2d.clone().unwrap_or_default();
        EditorHostResponse::success(Some(transform_2d_value(&transform)))
    }

    fn node_transform_3d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(node) = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        if node.dimension != NodeDimension::D3 {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                match node.dimension {
                    NodeDimension::General => {
                        "a general node has no transform of any kind".to_string()
                    }
                    NodeDimension::D2 => "2D nodes must be read through GetTransform2D".to_string(),
                    NodeDimension::D3 => unreachable!(),
                },
            );
        }
        let Some((position, rotation, scale)) = node.transform_3d_shape() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "3D node did not expose a 3D transform".to_string(),
            );
        };
        EditorHostResponse::success(Some(transform_value(position, rotation, scale)))
    }

    fn set_node_transform_2d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(transform) = request.arguments.get("transform").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires object argument 'transform'.",
                    request.api
                ),
            );
        };
        let position = match vec2_arg(request, Some(transform), "position") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let rotation = match f32_arg(request, Some(transform), "rotation") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let scale = match vec2_arg(request, Some(transform), "scale") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_node_transform_2d(&node_id, position, rotation, scale),
            None,
        )
    }

    fn set_node_transform_3d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(transform) = request.arguments.get("transform").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires object argument 'transform'.",
                    request.api
                ),
            );
        };
        let position = match vec3_arg(request, Some(transform), "position") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let rotation = match quat_arg(request, Some(transform), "rotation") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let scale = match vec3_arg(request, Some(transform), "scale") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_node_transform_3d(&node_id, position, rotation, scale),
            None,
        )
    }

    fn set_node_active_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let enabled = match bool_arg(request, "enabled") {
            Ok(enabled) => enabled,
            Err(response) => return response,
        };
        command_response(self.service.set_node_active(&node_id, enabled), None)
    }

    fn set_selection_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let nodes: Vec<String> = match request.arguments.get("nodes") {
            Some(EditorHostValue::List(values)) => values
                .iter()
                .filter_map(EditorHostValue::as_str)
                .map(str::to_string)
                .filter(|id| !id.is_empty())
                .collect(),
            _ => optional_string_arg(request, "node")
                .filter(|id| !id.is_empty())
                .into_iter()
                .collect(),
        };
        match nodes.as_slice() {
            [] => EditorHostResponse::success(None),
            [one] => command_response(self.service.select_node(one), None),
            many => command_response(self.service.select_nodes(many), None),
        }
    }

    fn node_asset_instantiate_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_asset_path = match string_arg(request, "nodeAssetPath") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let parent = optional_string_arg(request, "parent");
        match self
            .service
            .instantiate_node_asset(&node_asset_path, parent)
        {
            Ok(id) => EditorHostResponse::success(Some(EditorHostValue::String(id))),
            Err(result) => command_response(result, None),
        }
    }

    fn node_asset_create_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.service.create_node_asset(&node_id, &name);
        command_response(result, path.map(EditorHostValue::String))
    }
    fn set_component_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_component_field(&component, &field, &value),
            None,
        )
    }

    fn set_script_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match string_arg(request, "script") {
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
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_script_field(&script, &field, &value),
            None,
        )
    }
}

fn transform_value(position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> EditorHostValue {
    object([
        ("position", f32_list(position)),
        ("rotation", f32_list(rotation)),
        ("scale", f32_list(scale)),
    ])
}

fn transform_2d_value(transform: &Transform2DData) -> EditorHostValue {
    object([
        ("position", f32_list(transform.position)),
        (
            "rotation",
            EditorHostValue::F64(f64::from(transform.rotation)),
        ),
        ("scale", f32_list(transform.scale)),
    ])
}

fn f32_list<const N: usize>(values: [f32; N]) -> EditorHostValue {
    EditorHostValue::List(
        values
            .into_iter()
            .map(|value| EditorHostValue::F64(f64::from(value)))
            .collect(),
    )
}
