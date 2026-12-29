use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::WorldRoute,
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
        queries::world as snapshot_queries,
        route_args::{
            bool_arg, host_integer, integer_arg, object_field, object_string_field, optional_string_arg, quat_arg,
            string_arg, vec3_arg,
        },
        values::{command_response, node_snapshot_value},
    },
    state::{NewNodeParent, ReparentPlacement},
};
use std::collections::BTreeMap;

fn invalid_options(message: &str) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}

/// The `options` object of `request`; `None` when it has none.
fn options_arg(request: &EditorHostRequest) -> Result<Option<&BTreeMap<String, EditorHostValue>>, EditorHostResponse> {
    match request.arguments.get("options") {
        None | Some(EditorHostValue::Null) => Ok(None),
        Some(value) => object_field(value)
            .map(Some)
            .ok_or_else(|| invalid_options("options must be an object")),
    }
}

/// Where Reparent's `options` put the node, and which transform it keeps.
pub(in crate::host) fn reparent_placement(
    options: &BTreeMap<String, EditorHostValue>,
) -> Result<ReparentPlacement, EditorHostResponse> {
    let keep_world = match options.get("mode") {
        None | Some(EditorHostValue::Null) => false,
        Some(EditorHostValue::String(mode)) if mode == "KeepLocalTransform" => false,
        Some(EditorHostValue::String(mode)) if mode == "KeepWorldTransform" => true,
        Some(_) => {
            return Err(invalid_options(
                "options.mode must be KeepWorldTransform or KeepLocalTransform",
            ));
        }
    };
    let sibling_index = match options.get("siblingIndex") {
        None | Some(EditorHostValue::Null) => None,
        Some(value) => Some(
            host_integer::<usize>(value)
                .ok_or_else(|| invalid_options("options.siblingIndex must be a non-negative integer"))?,
        ),
    };
    Ok(ReparentPlacement {
        sibling_index,
        keep_world,
    })
}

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
        WorldRoute::WorldWorldNodesGetRootNodes => snapshot_queries::root_nodes(&host.snapshot()),
        WorldRoute::WorldWorldNodesGetChildren => host.world_children_route(request),
        WorldRoute::WorldWorldNodesGetNode => host.world_node_route(request),
        WorldRoute::WorldWorldNodesCapture => host.capture_world_node_route(request),
        WorldRoute::WorldWorldNodesRename => host.rename_world_node_route(request),
        WorldRoute::WorldWorldNodesCreateNode => host.create_world_node_route(request),
        WorldRoute::WorldWorldNodesDuplicate => host.world_node_command_route(request, WorldNodeCommand::Duplicate),
        WorldRoute::WorldWorldNodesDelete => host.world_node_command_route(request, WorldNodeCommand::Delete),
        WorldRoute::WorldWorldNodesReparent => host.reparent_node_route(request),
        WorldRoute::WorldWorldNodesReorder => host.reorder_node_route(request),
        WorldRoute::WorldWorldNodesSetEnabled => host.set_node_active_route(request),
        WorldRoute::WorldWorldNodesGetTransform2D => host.node_transform_2d_route(request),
        WorldRoute::WorldWorldNodesSetTransform2D => host.set_node_transform_2d_route(request),
        WorldRoute::WorldWorldNodesGetTransform3D => host.node_transform_3d_route(request),
        WorldRoute::WorldWorldNodesSetTransform3D => host.set_node_transform_3d_route(request),
        WorldRoute::WorldWorldNodesFindByName => snapshot_queries::find_node_by_name(&host.snapshot(), request),
        WorldRoute::WorldWorldNodesFindAllByName => snapshot_queries::find_all_nodes_by_name(&host.snapshot(), request),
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
            Some(key) => match acacia_node::engine::node_dimension_from_serialized_key(&key) {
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
        let (result, node_id) = self.create_node_with_options(name.as_deref(), parent, transform, dimension);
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
        match command {
            WorldNodeCommand::Duplicate => {
                let (result, ids) = self.duplicate_nodes(&[node_id.as_str()]);
                command_response(result, ids.into_iter().next().map(EditorHostValue::String))
            }
            WorldNodeCommand::Delete => {
                let keep_children = match options_arg(request) {
                    Ok(options) => options.and_then(|options| options.get("keepChildren")),
                    Err(response) => return response,
                };
                match keep_children {
                    None | Some(EditorHostValue::Bool(false)) => {
                        command_response(self.delete_nodes(&[node_id.as_str()]), None)
                    }
                    Some(EditorHostValue::Bool(true)) => {
                        command_response(self.delete_node_keeping_children(&node_id), None)
                    }
                    Some(_) => invalid_options("options.keepChildren must be a bool"),
                }
            }
        }
    }

    fn reparent_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let child_id = match string_arg(request, "node") {
            Ok(child_id) => child_id,
            Err(response) => return response,
        };
        let new_parent_id = optional_string_arg(request, "newParent");
        let placement =
            match options_arg(request).and_then(|options| reparent_placement(options.unwrap_or(&BTreeMap::new()))) {
                Ok(placement) => placement,
                Err(response) => return response,
            };
        command_response(
            self.reparent_node_placed(&child_id, new_parent_id.as_deref(), placement),
            None,
        )
    }

    fn reorder_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let sibling_index = match integer_arg::<i32>(request, "siblingIndex") {
            Ok(sibling_index) => sibling_index,
            Err(response) => return response,
        };
        command_response(self.reorder_node(&node_id, sibling_index), None)
    }

    fn world_children_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        snapshot_queries::node_children(&self.snapshot(), request)
    }

    fn world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        snapshot_queries::world_node(&self.snapshot(), request)
    }

    /// Answer with the snapshot of the authored node that holds the named
    /// node: the node itself with its subtree, or for a node an instance
    /// expands, the root of that instance.
    fn capture_world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let mut context = self.edit_context();
        let state = &*context.state();
        let captured = state
            .authored_holder_id(&node_id)
            .and_then(|holder| state.capture_node_snapshot(holder).ok());
        let Some(snapshot) = captured else {
            return snapshot_queries::missing_node_response(&node_id);
        };
        match node_snapshot_value(&snapshot) {
            Ok(value) => EditorHostResponse::success(Some(value)),
            Err(error) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' has no snapshot: {error}."),
            ),
        }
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
