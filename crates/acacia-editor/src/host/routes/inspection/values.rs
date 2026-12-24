use super::{
    args::{component_type_arg, node_targets_arg, property_path_arg},
    schema::{
        component_descriptor, is_structured_property_value, missing_component_manifest_response,
        property_value_to_edit_string, property_value_to_field_value, property_value_to_reference_type,
    },
    script_values::script_of,
};
use crate::host::{command_response, request_number, string_arg};
use crate::play::LiveNodeEdit;
use crate::session::{EditorSession, InspectorNodeAction};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

#[path = "values/scripts.rs"]
mod scripts;

impl EditorSession {
    pub(super) fn inspector_array_edit_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match component_type_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        let op_name = match string_arg(request, "op") {
            Ok(op) => op,
            Err(response) => return response,
        };
        let invalid =
            |message: &str| EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message.to_string());
        let op = match op_name.as_str() {
            "insert" => crate::state::ComponentArrayOp::Insert,
            "remove" => match request_number(request, "index").map(|n| n as usize) {
                Some(index) => crate::state::ComponentArrayOp::Remove(index),
                None => return invalid("ArrayEdit 'remove' requires a numeric 'index'."),
            },
            "move" => match (
                request_number(request, "from").map(|n| n as usize),
                request_number(request, "to").map(|n| n as usize),
            ) {
                (Some(from), Some(to)) => crate::state::ComponentArrayOp::Move { from, to },
                _ => return invalid("ArrayEdit 'move' requires numeric 'from' and 'to'."),
            },
            other => {
                return invalid(&format!("ArrayEdit 'op' must be insert/remove/move, got '{other}'."));
            }
        };
        // Edits target the request's `node` directly; no selection side effect.
        if let Some(script) = self.inspector_script_name(&component) {
            let named = Some(LiveNodeEdit::Scripts);
            if self.is_running_only_node(&entity) {
                let result = self.edit_running_node(&entity, named, |state| {
                    state.mutate_node_script_array(&entity, &script, &path, op)
                });
                return command_response(result, None);
            }
            let result = self.acting_on_game(&entity, named, |session| {
                session.mutate_node_script_array(&entity, &script, &path, op)
            });
            return command_response(result, None);
        }
        if self.is_running_only_node(&entity) {
            let result = self.edit_running_node(&entity, None, |state| {
                state.mutate_node_component_array(&entity, &component, &path, op)
            });
            return command_response(result, None);
        }
        let result = self.acting_on_game(&entity, None, |session| {
            session.mutate_node_component_array(&entity, &component, &path, op)
        });
        command_response(result, None)
    }

    /// SetValue on `node`, or on every node of `nodes` as one undo step that
    /// keeps the selection: each target runs its own write, with the hooks of
    /// its component editor, and one that fails takes back the others.
    pub(super) fn inspector_set_value_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let targets = match node_targets_arg(request) {
            Ok(targets) => targets,
            Err(response) => return response,
        };
        let component = match component_type_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        let Some(requested_value) = request.arguments.get("value") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires property value argument 'value'.", request.api),
            );
        };
        if let [entity] = targets.as_slice() {
            return self.inspector_set_value(entity, &component, &path, requested_value);
        }
        let name = self
            .inspector_script_name(&component)
            .unwrap_or_else(|| component.clone());
        let written = self.write_each_node(&format!("Edit {name}.{path}"), &targets, |session, entity| {
            let response = session.inspector_set_value(entity, &component, &path, requested_value);
            if response.error.is_some() {
                Err(response)
            } else {
                Ok(response)
            }
        });
        let mut written = match written {
            Ok(written) => written,
            Err(response) => return response,
        };
        let mut response = written.remove(0);
        for hint in written.into_iter().flat_map(|written| written.refresh_hints) {
            if !response.refresh_hints.contains(&hint) {
                response.refresh_hints.push(hint);
            }
        }
        response
    }

    /// SetValue on node `entity` alone. Every kind of value writes the node
    /// the request names and leaves the selection as it is.
    fn inspector_set_value(
        &mut self,
        entity: &str,
        component: &str,
        path: &str,
        requested_value: &EditorHostValue,
    ) -> EditorHostResponse {
        if let Some(script) = self.inspector_script_name(component) {
            return self.inspector_set_script_value(entity, &script, path, requested_value);
        }
        let running = self.is_running_only_node(entity);
        let (descriptor_name, root_ty) = {
            let snapshot = self.snapshot();
            if let Some(script) = script_of(&snapshot, component) {
                return self.set_script_value(&snapshot, entity, script, path, requested_value);
            }
            if !snapshot.component_manifest_available {
                return missing_component_manifest_response();
            }
            let Some(descriptor) = component_descriptor(&snapshot.component_descriptors, component) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                );
            };
            // `path` may be nested (`waypoints[2].speed`); validate the root field
            // here and let the session resolve and check the remaining segments.
            let root = path.split(['.', '[']).next().unwrap_or(path);
            let Some(field) = descriptor.fields.iter().find(|field| field.name == root) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{}' has no field '{root}'.", descriptor.name),
                );
            };
            let node = snapshot.nodes.iter().find(|node| node.id == entity);
            if node.is_none() && !running {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Node '{entity}' was not found."),
                );
            }
            if !running && !node.is_some_and(|node| node.components.contains_key(&descriptor.name)) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{}' is not attached to node '{entity}'.", descriptor.name),
                );
            }
            (descriptor.name.clone(), field.ty.clone())
        };
        // The game gets the component's fields whether or not the authored
        // value changed, since the game may have changed it.
        let named = Some(LiveNodeEdit::ComponentFields(descriptor_name.clone()));
        if root_ty.contains_reference() {
            let selected_type = match property_value_to_reference_type(requested_value) {
                Ok(selected_type) => selected_type,
                Err(message) => {
                    return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message);
                }
            };
            if running {
                let result = self.edit_running_node(entity, named, |state| {
                    state.set_node_component_reference_type(entity, &descriptor_name, path, selected_type)
                });
                return command_response(result, None);
            }
            let result = self.acting_on_game(entity, named, |session| {
                session.set_node_component_reference_type(entity, &descriptor_name, path, selected_type)
            });
            return command_response(result, None);
        }
        // Arrays and tables are written as values; scalars through their text
        // form.
        if is_structured_property_value(requested_value) {
            if running {
                let result = self.edit_running_node(entity, named, |state| {
                    state.set_node_component_field_with(entity, &descriptor_name, path, |leaf_ty| {
                        property_value_to_field_value(leaf_ty, requested_value, &descriptor_name, path)
                    })
                });
                return command_response(result, None);
            }
            let result = self.acting_on_game(entity, named, |session| {
                session.set_node_component_field_with(entity, &descriptor_name, path, |leaf_ty| {
                    property_value_to_field_value(leaf_ty, requested_value, &descriptor_name, path)
                })
            });
            return command_response(result, None);
        }
        let edit_value = match property_value_to_edit_string(requested_value) {
            Ok(value) => value,
            Err(message) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message);
            }
        };
        if running {
            let result = self.edit_running_node(entity, named, |state| {
                state.set_node_component_field(entity, &descriptor_name, path, &edit_value)
            });
            return command_response(result, None);
        }
        let result = self.acting_on_game(entity, named, |session| {
            session.set_node_component_field(entity, &descriptor_name, path, &edit_value)
        });
        command_response(result, None)
    }

    pub(super) fn inspector_reset_component_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::ResetComponent(&component);
        command_response(self.act_on_node(&entity, action), None)
    }

    pub(super) fn inspector_revert_property_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match component_type_arg(request) {
            Ok(component) => match self.inspector_script_name(&component) {
                Some(script) => script,
                None => match self.inspector_component_name_arg(request) {
                    Ok(component) => component,
                    Err(response) => return response,
                },
            },
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::RevertProperty {
            component: &component,
            field: &path,
        };
        command_response(self.act_on_node(&entity, action), None)
    }

    pub(super) fn inspector_revert_all_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        command_response(self.act_on_node(&entity, InspectorNodeAction::RevertAll), None)
    }
}
