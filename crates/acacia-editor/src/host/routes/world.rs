use crate::session::EditorSession;
use acacia_editor_protocol::{
    routes::WorldRoute, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

#[path = "world/inspector.rs"]
mod inspector;
#[path = "world/node_assets.rs"]
mod node_assets;
#[path = "world/selection.rs"]
mod selection;
#[path = "world/transforms.rs"]
mod transforms;

use crate::{
    host::{
        bool_arg, command_response, i32_arg, object_field, object_string_field,
        optional_string_arg, quat_arg, string_arg, vec3_arg, world_node_value_with_children,
    },
    session::EditorCommandStatus,
    state::{NewNodeParent, NodeDimension},
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: WorldRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        WorldRoute::WorldSelectionNodes => host.selection_nodes_route(),
        WorldRoute::WorldSelectionActive => host.selection_active_route(),
        WorldRoute::WorldSelectionSet => host.set_selection_route(request),
        WorldRoute::WorldSelectionClear => host.clear_selection_route(),
        WorldRoute::WorldWorldNodesGetRootNodes => {
            let snapshot = host.snapshot();
            let roots = snapshot
                .nodes
                .iter()
                .filter(|node| node.parent_id.is_none())
                .cloned()
                .map(|node| world_node_value_with_children(&snapshot, node))
                .collect::<Vec<_>>();
            EditorHostResponse::success(Some(EditorHostValue::List(roots)))
        }
        WorldRoute::WorldWorldNodesGetChildren => host.world_children_route(request),
        WorldRoute::WorldWorldNodesGetNode => host.world_node_route(request),
        WorldRoute::WorldWorldNodesRename => host.rename_world_node_route(request),
        WorldRoute::WorldWorldNodesCreateNode => host.create_world_node_route(request),
        WorldRoute::WorldWorldNodesDuplicate => {
            host.world_node_command_route(request, WorldNodeCommand::Duplicate)
        }
        WorldRoute::WorldWorldNodesDelete => {
            host.world_node_command_route(request, WorldNodeCommand::Delete)
        }
        WorldRoute::WorldWorldNodesReparent => host.reparent_node_route(request),
        WorldRoute::WorldWorldNodesReorder => host.reorder_node_route(request),
        WorldRoute::WorldWorldNodesSetEnabled => host.set_node_active_route(request),
        WorldRoute::WorldWorldNodesGetTransform2D => host.node_transform_2d_route(request),
        WorldRoute::WorldWorldNodesSetTransform2D => host.set_node_transform_2d_route(request),
        WorldRoute::WorldWorldNodesGetTransform3D => host.node_transform_3d_route(request),
        WorldRoute::WorldWorldNodesSetTransform3D => host.set_node_transform_3d_route(request),
        WorldRoute::WorldWorldNodesFindByName => {
            let name = match string_arg(request, "name") {
                Ok(name) => name,
                Err(response) => return response,
            };
            let value = host
                .snapshot()
                .nodes
                .into_iter()
                .find(|node| node.name == name)
                .map(|node| node.id.into())
                .unwrap_or(EditorHostValue::Null);
            EditorHostResponse::success(Some(value))
        }
        WorldRoute::WorldNodeAssetsInstantiate => host.node_asset_instantiate_route(request),
        WorldRoute::WorldNodeAssetsCreateNodeAsset => host.node_asset_create_route(request),
        WorldRoute::WorldWorldInspectorSetComponentField => host.set_component_field_route(request),
        WorldRoute::WorldWorldInspectorSetScriptField => host.set_script_field_route(request),
    }
}

#[derive(Clone, Copy)]
enum WorldNodeCommand {
    Duplicate,
    Delete,
}

impl EditorSession {
    fn rename_world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        self.select_node(&node_id);
        command_response(self.rename_selected_node(&name), None)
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
        // session directly with `NewNodeParent::SelectionOrTopLevel`.)
        let parent = match parent.as_deref() {
            Some(parent_id) if !parent_id.is_empty() => NewNodeParent::Under(parent_id),
            _ => NewNodeParent::TopLevel,
        };
        let (result, node_id) =
            self.create_node_with_options(name.as_deref(), parent, transform, dimension);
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
        self.select_node(&node_id);
        let result = match command {
            WorldNodeCommand::Duplicate => self.duplicate_selected_node(),
            WorldNodeCommand::Delete => self.delete_selected_node(),
        };
        let value = (matches!(command, WorldNodeCommand::Duplicate)
            && result.status != EditorCommandStatus::Failed)
            .then(|| self.snapshot().selected_node_id)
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
            self.reparent_node(&child_id, new_parent_id.as_deref()),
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
        command_response(self.reorder_node(&node_id, sibling_index), None)
    }

    fn world_children_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let snapshot = self.snapshot();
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
        let snapshot = self.snapshot();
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

    fn set_node_active_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let enabled = match bool_arg(request, "enabled") {
            Ok(enabled) => enabled,
            Err(response) => return response,
        };
        command_response(self.set_node_active(&node_id, enabled), None)
    }
}
