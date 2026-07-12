use super::{
    args::{component_type_arg, property_path_arg},
    schema::{
        component_descriptor, missing_component_manifest_response, property_reference_value,
        property_value_for_field, property_value_to_edit_string, property_value_to_reference_type,
    },
};
use crate::host::{
    command_response, request_number, string_arg, EditorHost, EditorHostErrorKind,
    EditorHostRequest, EditorHostResponse,
};
impl EditorHost {
    pub(super) fn inspector_get_value_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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
        let snapshot = self.service.snapshot();
        let Some(manifest) = self.service.component_manifest() else {
            return missing_component_manifest_response();
        };
        let Some(descriptor) = component_descriptor(manifest, &component) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Component '{component}' is not in the descriptor manifest."),
            );
        };
        let root = path.split(['.', '[']).next().unwrap_or(path.as_str());
        let Some(field) = descriptor.fields.iter().find(|field| field.name == root) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Component '{}' has no field '{root}'.", descriptor.name),
            );
        };
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let Some(table) = node
            .components
            .get(&descriptor.name)
            .and_then(toml::Value::as_table)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "Component '{}' is not attached to node '{entity}'.",
                    descriptor.name
                ),
            );
        };
        if field.ty.contains_reference() {
            return match self
                .service
                .component_reference_value(&entity, &descriptor.name, &path)
            {
                Ok(value) => EditorHostResponse::success(Some(property_reference_value(
                    value.reference_id,
                    value.concrete_type_id,
                    &value.declared_type,
                ))),
                Err(error) => EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Reference value unavailable: {error}"),
                ),
            };
        }
        if path != root {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "Component '{}' has no scalar field '{path}'.",
                    descriptor.name
                ),
            );
        }
        EditorHostResponse::success(Some(property_value_for_field(
            &field.ty,
            table.get(&field.name),
            field.default_value.as_ref(),
            Some(&node.refs),
        )))
    }

    pub(super) fn inspector_array_edit_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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
        let invalid = |message: &str| {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message.to_string())
        };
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
                return invalid(&format!(
                    "ArrayEdit 'op' must be insert/remove/move, got '{other}'."
                ))
            }
        };
        // Edits target the request's `node` directly; no selection side effect.
        command_response(
            self.service
                .mutate_node_component_array(&entity, &component, &path, op),
            None,
        )
    }

    pub(super) fn inspector_set_value_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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
        let Some(requested_value) = request.arguments.get("value") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires property value argument 'value'.",
                    request.api
                ),
            );
        };
        let (descriptor_name, root_ty) = {
            let snapshot = self.service.snapshot();
            let Some(manifest) = self.service.component_manifest() else {
                return missing_component_manifest_response();
            };
            let Some(descriptor) = component_descriptor(manifest, &component) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                );
            };
            // `path` may be nested (`waypoints[2].speed`); validate the root field
            // here and let the service resolve and check the remaining segments.
            let root = path.split(['.', '[']).next().unwrap_or(path.as_str());
            let Some(field) = descriptor.fields.iter().find(|field| field.name == root) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{}' has no field '{root}'.", descriptor.name),
                );
            };
            let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Node '{entity}' was not found."),
                );
            };
            if !node.components.contains_key(&descriptor.name) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!(
                        "Component '{}' is not attached to node '{entity}'.",
                        descriptor.name
                    ),
                );
            }
            (descriptor.name.clone(), field.ty.clone())
        };
        if root_ty.contains_reference() {
            let selected_type = match property_value_to_reference_type(requested_value) {
                Ok(selected_type) => selected_type,
                Err(message) => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        message,
                    )
                }
            };
            return command_response(
                self.service.set_node_component_reference_type(
                    &entity,
                    &descriptor_name,
                    &path,
                    selected_type,
                ),
                None,
            );
        }
        let edit_value = match property_value_to_edit_string(requested_value) {
            Ok(value) => value,
            Err(message) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
            }
        };
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_component_field(&descriptor_name, &path, &edit_value),
            None,
        )
    }

    pub(super) fn inspector_reset_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        command_response(
            self.service.reset_component_on_node(&entity, &component),
            None,
        )
    }

    pub(super) fn inspector_revert_property_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        command_response(
            self.service
                .revert_instance_property(&entity, &component, &path),
            None,
        )
    }

    pub(super) fn inspector_revert_all_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        command_response(self.service.revert_all_instance_overrides(&entity), None)
    }
}
