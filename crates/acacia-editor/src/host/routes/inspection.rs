use std::collections::BTreeMap;

use acacia_api_desc::{
    ComponentDescriptor, DescriptorManifest, DescriptorValue, FieldDescriptor, FieldType,
};

use crate::{
    host::{
        bool_arg, command_response, object, object_bool_field, object_f64_field, object_i64_field,
        object_string_field, optional_string_arg, request_number, string_arg, EditorHost,
        EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::EditorCommandResult,
    state::{EditorPanelSnapshot, Node},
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

    fn inspector_component_schemas_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let schemas = self
            .service
            .component_manifest()
            .map(|manifest| {
                attached_component_descriptors(node, manifest)
                    .into_iter()
                    .map(component_schema_value)
                    .collect()
            })
            .unwrap_or_default();
        EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
    }

    fn inspector_attachable_components_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let schemas = self
            .service
            .component_manifest()
            .map(|manifest| {
                manifest
                    .components
                    .iter()
                    .filter(|descriptor| {
                        descriptor.classification.authoring
                            && !descriptor.classification.hidden
                            && !node.components.contains_key(&descriptor.name)
                    })
                    .map(component_schema_value)
                    .collect()
            })
            .unwrap_or_default();
        EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
    }

    fn inspector_attach_component_route(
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
            self.service.attach_component_to_node(&entity, &component),
            None,
        )
    }

    fn inspector_remove_component_route(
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
            self.service.remove_component_from_node(&entity, &component),
            None,
        )
    }

    fn inspector_attachable_scripts_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        if !snapshot.nodes.iter().any(|node| node.id == entity) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        }
        let scripts = self
            .service
            .attachable_scripts(&entity)
            .into_iter()
            .map(EditorHostValue::String)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(scripts)))
    }

    fn inspector_attach_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        command_response(self.service.attach_script_to_node(&entity, &script), None)
    }

    fn inspector_detach_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        command_response(self.service.detach_script_from_node(&entity, &script), None)
    }

    fn inspector_set_script_enabled_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        let enabled = match bool_arg(request, "enabled") {
            Ok(enabled) => enabled,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_script_enabled_on_node(&entity, &script, enabled),
            None,
        )
    }

    fn inspector_get_value_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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
        let Some(field) = descriptor.fields.iter().find(|field| field.name == path) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Component '{}' has no field '{path}'.", descriptor.name),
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
        EditorHostResponse::success(Some(property_value_for_field(
            &field.ty,
            table.get(&field.name),
            field.default_value.as_ref(),
        )))
    }

    fn inspector_array_edit_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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

    fn inspector_set_value_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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
        let edit_value = match request
            .arguments
            .get("value")
            .map(property_value_to_edit_string)
            .transpose()
        {
            Ok(Some(value)) => value,
            Ok(None) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires property value argument 'value'.",
                        request.api
                    ),
                );
            }
            Err(message) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message);
            }
        };
        let descriptor_name = {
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
            if !descriptor.fields.iter().any(|field| field.name == root) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{}' has no field '{root}'.", descriptor.name),
                );
            }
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
            descriptor.name.clone()
        };
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_component_field(&descriptor_name, &path, &edit_value),
            None,
        )
    }

    fn inspector_reset_component_route(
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

    fn inspector_revert_property_route(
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

    fn inspector_revert_all_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        command_response(self.service.revert_all_instance_overrides(&entity), None)
    }

    fn inspector_component_name_arg(
        &self,
        request: &EditorHostRequest,
    ) -> Result<String, EditorHostResponse> {
        let component = component_type_arg(request)?;
        let Some(manifest) = self.service.component_manifest() else {
            return Err(missing_component_manifest_response());
        };
        component_descriptor(manifest, &component)
            .map(|descriptor| descriptor.name.clone())
            .ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                )
            })
    }

    fn register_inspector_editor_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let descriptor = match inspector_editor_descriptor_arg(request) {
            Ok(descriptor) => descriptor,
            Err(response) => return response,
        };
        let EditorHostValue::Object(fields) = &descriptor else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Inspector editor descriptor was not an object.",
            );
        };
        let id =
            object_string_field(fields, "id").unwrap_or_else(|| "inspector-editor".to_string());
        self.inspector_editor_registry.insert(id, descriptor);
        command_response(
            EditorCommandResult::succeeded(
                "Inspector editor registered.",
                "inspector",
                vec![crate::service::EditorRefreshHint::Inspector],
            ),
            None,
        )
    }

    fn registered_inspector_editors_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(EditorHostValue::List(
            self.inspector_editor_registry.values().cloned().collect(),
        )))
    }
}

fn node_targets_arg(request: &EditorHostRequest) -> Result<Vec<String>, EditorHostResponse> {
    if let Some(node) = optional_string_arg(request, "node") {
        return Ok(vec![node]);
    }

    let Some(value) = request.arguments.get("nodes") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string argument 'node' or list argument 'nodes'.",
                request.api
            ),
        ));
    };
    let EditorHostValue::List(values) = value else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires 'nodes' to be a list.", request.api),
        ));
    };

    values
        .iter()
        .map(|value| {
            value.as_str().map(str::to_string).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires every 'nodes' item to be a string.",
                        request.api
                    ),
                )
            })
        })
        .collect()
}

fn component_type_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    let Some(value) = request.arguments.get("componentType") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires component type argument 'componentType'.",
                request.api
            ),
        ));
    };

    component_type_value(value)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' received an empty component type.", request.api),
            )
        })
}

fn component_type_value(value: &EditorHostValue) -> Option<String> {
    match value {
        EditorHostValue::String(value) => Some(value.clone()),
        EditorHostValue::Object(fields) => object_string_field(fields, "stableId")
            .filter(|value| !value.is_empty())
            .or_else(|| object_string_field(fields, "displayName")),
        _ => None,
    }
}

fn property_path_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    let Some(value) = request.arguments.get("path") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires property path argument 'path'.",
                request.api
            ),
        ));
    };
    property_path_value(value)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' received an empty property path.", request.api),
            )
        })
}

fn property_path_value(value: &EditorHostValue) -> Option<String> {
    match value {
        EditorHostValue::String(value) => Some(value.clone()),
        EditorHostValue::Object(fields) => object_string_field(fields, "value"),
        _ => None,
    }
}

fn inspector_editor_descriptor_arg(
    request: &EditorHostRequest,
) -> Result<EditorHostValue, EditorHostResponse> {
    let Some(EditorHostValue::Object(fields)) = request.arguments.get("descriptor") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires object argument 'descriptor'.",
                request.api
            ),
        ));
    };
    let id = object_string_field(fields, "id").filter(|id| !id.is_empty());
    let Some(id) = id else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Inspector editor descriptor id cannot be empty.",
        ));
    };
    let component_type = fields
        .get("componentType")
        .and_then(component_type_value)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Inspector editor descriptor requires componentType.",
            )
        })?;
    let display_name = object_string_field(fields, "displayName").unwrap_or_else(|| id.clone());
    let priority = fields
        .get("priority")
        .and_then(EditorHostValue::as_i64)
        .unwrap_or_default();
    Ok(object([
        ("id", id.into()),
        (
            "componentType",
            object([
                ("stableId", component_type.clone().into()),
                ("displayName", component_type.into()),
            ]),
        ),
        ("displayName", display_name.into()),
        ("priority", EditorHostValue::I64(priority)),
    ]))
}

fn component_descriptor<'a>(
    manifest: &'a DescriptorManifest,
    component: &str,
) -> Option<&'a ComponentDescriptor> {
    manifest.components.iter().find(|descriptor| {
        descriptor.name == component
            || descriptor.key.as_str() == component
            || descriptor.id.to_string() == component
            || (!descriptor.display_name.is_empty() && descriptor.display_name == component)
    })
}

fn missing_component_manifest_response() -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        "No component descriptor manifest is loaded.",
    )
}

fn attached_component_descriptors<'a>(
    node: &Node,
    manifest: &'a DescriptorManifest,
) -> Vec<&'a ComponentDescriptor> {
    node.components
        .keys()
        .filter_map(|component| component_descriptor(manifest, component))
        .collect()
}

fn inspector_context_value(
    snapshot: &EditorPanelSnapshot,
    manifest: &DescriptorManifest,
    targets: &[String],
) -> EditorHostValue {
    let target_values = EditorHostValue::List(
        targets
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect(),
    );
    let Some(first_target) = targets.first() else {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
        ]);
    };
    let Some(first_node) = snapshot.nodes.iter().find(|node| node.id == *first_target) else {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
        ]);
    };

    let component_states = attached_component_descriptors(first_node, manifest)
        .into_iter()
        .map(|descriptor| inspector_component_state_value(snapshot, manifest, targets, descriptor))
        .collect();
    object([
        ("nodes", target_values),
        ("components", EditorHostValue::List(component_states)),
    ])
}

fn inspector_component_state_value(
    snapshot: &EditorPanelSnapshot,
    _manifest: &DescriptorManifest,
    targets: &[String],
    descriptor: &ComponentDescriptor,
) -> EditorHostValue {
    let properties = descriptor
        .fields
        .iter()
        .filter(|field| field.visibility.editor_visible)
        .map(|field| {
            let values = targets
                .iter()
                .filter_map(|target| {
                    snapshot
                        .nodes
                        .iter()
                        .find(|node| node.id == *target)
                        .and_then(|node| node.components.get(&descriptor.name))
                        .and_then(toml::Value::as_table)
                        .map(|table| {
                            property_value_for_field(
                                &field.ty,
                                table.get(&field.name),
                                field.default_value.as_ref(),
                            )
                        })
                })
                .collect::<Vec<_>>();
            let first = values.first().cloned().unwrap_or_else(|| {
                property_value_for_field(&field.ty, None, field.default_value.as_ref())
            });
            let has_multiple_values = values.iter().any(|value| value != &first);
            // A property is overridden if any target's effective value differs
            // from its node_asset baseline (only set for node_asset-instance members).
            let is_overridden = targets.iter().any(|target| {
                let Some(baseline_components) = snapshot.instance_baselines.get(target) else {
                    return false;
                };
                let Some(node) = snapshot.nodes.iter().find(|node| node.id == *target) else {
                    return false;
                };
                let Some(table) = node
                    .components
                    .get(&descriptor.name)
                    .and_then(toml::Value::as_table)
                else {
                    return false;
                };
                let value = property_value_for_field(
                    &field.ty,
                    table.get(&field.name),
                    field.default_value.as_ref(),
                );
                let baseline = property_value_for_field(
                    &field.ty,
                    baseline_components
                        .get(&descriptor.name)
                        .and_then(toml::Value::as_table)
                        .and_then(|baseline| baseline.get(&field.name)),
                    field.default_value.as_ref(),
                );
                value != baseline
            });
            object([
                ("schema", property_schema_value(field)),
                ("value", first),
                ("hasMultipleValues", has_multiple_values.into()),
                ("isOverridden", is_overridden.into()),
            ])
        })
        .collect();
    object([
        ("schema", component_schema_value(descriptor)),
        ("properties", EditorHostValue::List(properties)),
    ])
}

fn component_schema_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("componentType", component_type_ref_value(descriptor)),
        (
            "displayName",
            component_display_name(descriptor).to_string().into(),
        ),
        ("source", "Generated".into()),
        ("allowMultiple", false.into()),
        (
            "properties",
            EditorHostValue::List(
                descriptor
                    .fields
                    .iter()
                    .filter(|field| field.visibility.editor_visible)
                    .map(property_schema_value)
                    .collect(),
            ),
        ),
    ])
}

fn component_type_ref_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("stableId", descriptor.key.as_str().to_string().into()),
        (
            "displayName",
            component_display_name(descriptor).to_string().into(),
        ),
    ])
}

fn component_display_name(descriptor: &ComponentDescriptor) -> &str {
    if descriptor.display_name.is_empty() {
        descriptor.name.as_str()
    } else {
        descriptor.display_name.as_str()
    }
}

fn property_schema_value(field: &FieldDescriptor) -> EditorHostValue {
    object([
        ("path", field.name.clone().into()),
        ("displayName", field_display_name(field).to_string().into()),
        ("kind", inspector_field_kind(&field.ty).into()),
        ("typeName", inspector_type_name(&field.ty).into()),
        ("source", "Generated".into()),
        ("isReadOnly", (!field_is_inline_editable(&field.ty)).into()),
        ("isNullable", false.into()),
        ("group", EditorHostValue::Null),
        ("tooltip", EditorHostValue::Null),
        ("min", EditorHostValue::Null),
        ("max", EditorHostValue::Null),
        ("options", property_options_value(&field.ty)),
    ])
}

fn field_display_name(field: &FieldDescriptor) -> &str {
    if field.display_name.is_empty() {
        field.name.as_str()
    } else {
        field.display_name.as_str()
    }
}

fn inspector_field_kind(ty: &FieldType) -> &'static str {
    match ty {
        FieldType::Bool => "Bool",
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => "Int",
        FieldType::F32 | FieldType::F64 => "Float",
        FieldType::String => "String",
        FieldType::Vec2 => "Vector2",
        FieldType::Vec3 => "Vector3",
        FieldType::Vec4 => "Vector4",
        FieldType::Quat => "Quaternion",
        FieldType::Color => "Color",
        FieldType::Enum { .. } => "Enum",
        FieldType::AssetRef { .. } => "Asset",
        FieldType::EntityRef => "Node",
        FieldType::Table { .. } => "Object",
        FieldType::Array { .. } => "Array",
        FieldType::Bytes | FieldType::Custom { .. } => "Object",
    }
}

fn inspector_type_name(ty: &FieldType) -> String {
    match ty {
        FieldType::Bool => "bool".to_string(),
        FieldType::I32 => "i32".to_string(),
        FieldType::I64 => "i64".to_string(),
        FieldType::U32 => "u32".to_string(),
        FieldType::U64 => "u64".to_string(),
        FieldType::F32 => "f32".to_string(),
        FieldType::F64 => "f64".to_string(),
        FieldType::String => "string".to_string(),
        FieldType::Vec2 => "Vector2".to_string(),
        FieldType::Vec3 => "Vector3".to_string(),
        FieldType::Vec4 => "Vector4".to_string(),
        FieldType::Quat => "Quaternion".to_string(),
        FieldType::Color => "Color".to_string(),
        FieldType::Enum { .. } => "enum".to_string(),
        FieldType::AssetRef { asset_type } => asset_type
            .as_ref()
            .map(|asset_type| asset_type.key.as_str().to_string())
            .unwrap_or_else(|| "Asset".to_string()),
        FieldType::EntityRef => "NodeRef".to_string(),
        FieldType::Table { .. } => "Table".to_string(),
        FieldType::Array { element } => format!("Array<{}>", inspector_type_name(element)),
        FieldType::Bytes => "bytes".to_string(),
        FieldType::Custom { descriptor } => descriptor.key.as_str().to_string(),
    }
}

fn property_options_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Enum { variants } => EditorHostValue::List(
            variants
                .iter()
                .map(|variant| {
                    object([
                        ("value", variant.clone().into()),
                        ("displayName", variant.clone().into()),
                    ])
                })
                .collect(),
        ),
        _ => EditorHostValue::List(Vec::new()),
    }
}

fn field_is_inline_editable(ty: &FieldType) -> bool {
    matches!(
        ty,
        FieldType::Bool
            | FieldType::I32
            | FieldType::I64
            | FieldType::U32
            | FieldType::U64
            | FieldType::F32
            | FieldType::F64
            | FieldType::String
            | FieldType::Vec2
            | FieldType::Vec3
            | FieldType::Vec4
            | FieldType::Quat
            | FieldType::Color
            | FieldType::Enum { .. }
            | FieldType::AssetRef { .. }
            | FieldType::EntityRef
    )
}

fn property_value_for_field(
    ty: &FieldType,
    stored: Option<&toml::Value>,
    default: Option<&DescriptorValue>,
) -> EditorHostValue {
    stored
        .map(|value| property_value_from_toml(ty, value))
        .or_else(|| default.map(|value| property_value_from_json(ty, &value.0)))
        .unwrap_or_else(|| property_default_value(ty))
}

fn property_value_from_toml(ty: &FieldType, value: &toml::Value) -> EditorHostValue {
    match ty {
        FieldType::Bool => {
            property_scalar_value("Bool", "boolValue", value.as_bool().unwrap_or(false).into())
        }
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => property_scalar_value(
            "Int64",
            "int64Value",
            EditorHostValue::I64(value.as_integer().unwrap_or(0)),
        ),
        FieldType::F32 | FieldType::F64 => property_scalar_value(
            "Double",
            "doubleValue",
            EditorHostValue::F64(toml_number(value).unwrap_or(0.0)),
        ),
        FieldType::String => property_text_value("String", value.as_str().unwrap_or_default()),
        FieldType::Vec2 => {
            property_vector_value("Vector2", "vector2Value", toml_number_list(value, 2))
        }
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", toml_number_list(value, 3))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", toml_number_list(value, 4))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(toml_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Color => property_vector_value(
            "Color",
            "colorValue",
            Some(toml_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Enum { .. } => property_text_value("Enum", value.as_str().unwrap_or_default()),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                value.as_str().unwrap_or_default().to_string().into(),
            );
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value(
            "Node",
            "nodeValue",
            value.as_str().unwrap_or_default().to_string().into(),
        ),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_from_json(ty: &FieldType, value: &serde_json::Value) -> EditorHostValue {
    match ty {
        FieldType::Bool => {
            property_scalar_value("Bool", "boolValue", value.as_bool().unwrap_or(false).into())
        }
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => property_scalar_value(
            "Int64",
            "int64Value",
            EditorHostValue::I64(value.as_i64().unwrap_or_else(|| {
                value
                    .as_u64()
                    .and_then(|value| i64::try_from(value).ok())
                    .unwrap_or(0)
            })),
        ),
        FieldType::F32 | FieldType::F64 => property_scalar_value(
            "Double",
            "doubleValue",
            EditorHostValue::F64(value.as_f64().unwrap_or(0.0)),
        ),
        FieldType::String => property_text_value("String", value.as_str().unwrap_or_default()),
        FieldType::Vec2 => {
            property_vector_value("Vector2", "vector2Value", json_number_list(value, 2))
        }
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", json_number_list(value, 3))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", json_number_list(value, 4))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(json_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Color => property_vector_value(
            "Color",
            "colorValue",
            Some(json_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Enum { .. } => property_text_value("Enum", value.as_str().unwrap_or_default()),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                value.as_str().unwrap_or_default().to_string().into(),
            );
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value(
            "Node",
            "nodeValue",
            value.as_str().unwrap_or_default().to_string().into(),
        ),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_default_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Bool => property_scalar_value("Bool", "boolValue", false.into()),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            property_scalar_value("Int64", "int64Value", EditorHostValue::I64(0))
        }
        FieldType::F32 | FieldType::F64 => {
            property_scalar_value("Double", "doubleValue", EditorHostValue::F64(0.0))
        }
        FieldType::String => property_text_value("String", ""),
        FieldType::Vec2 => property_vector_value("Vector2", "vector2Value", Some(vec![0.0, 0.0])),
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", Some(vec![0.0, 0.0, 0.0]))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", Some(vec![0.0, 0.0, 0.0, 0.0]))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(vec![0.0, 0.0, 0.0, 1.0]),
        ),
        FieldType::Color => {
            property_vector_value("Color", "colorValue", Some(vec![0.0, 0.0, 0.0, 1.0]))
        }
        FieldType::Enum { variants } => property_text_value(
            "Enum",
            variants.first().map(String::as_str).unwrap_or_default(),
        ),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert("assetValue".to_string(), String::new().into());
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value("Node", "nodeValue", String::new().into()),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_fields(kind: &'static str) -> BTreeMap<String, EditorHostValue> {
    BTreeMap::from([("kind".to_string(), kind.into())])
}

fn property_null_value() -> EditorHostValue {
    EditorHostValue::Object(property_value_fields("Null"))
}

fn property_scalar_value(
    kind: &'static str,
    field: &'static str,
    value: EditorHostValue,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), value);
    EditorHostValue::Object(fields)
}

fn property_text_value(kind: &'static str, value: &str) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert("textValue".to_string(), value.to_string().into());
    EditorHostValue::Object(fields)
}

fn property_vector_value(
    kind: &'static str,
    field: &'static str,
    values: Option<Vec<f64>>,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), f64_values(values.unwrap_or_default()));
    EditorHostValue::Object(fields)
}

fn toml_number(value: &toml::Value) -> Option<f64> {
    match value {
        toml::Value::Integer(value) => Some(*value as f64),
        toml::Value::Float(value) => Some(*value),
        _ => None,
    }
}

fn toml_number_list(value: &toml::Value, expected_len: usize) -> Option<Vec<f64>> {
    let toml::Value::Array(values) = value else {
        return None;
    };
    let numbers = values.iter().map(toml_number).collect::<Option<Vec<_>>>()?;
    (numbers.len() == expected_len).then_some(numbers)
}

fn json_number_list(value: &serde_json::Value, expected_len: usize) -> Option<Vec<f64>> {
    let serde_json::Value::Array(values) = value else {
        return None;
    };
    let numbers = values
        .iter()
        .map(serde_json::Value::as_f64)
        .collect::<Option<Vec<_>>>()?;
    (numbers.len() == expected_len).then_some(numbers)
}

fn property_value_to_edit_string(value: &EditorHostValue) -> Result<String, String> {
    match value {
        EditorHostValue::String(value) => Ok(value.clone()),
        EditorHostValue::Bool(value) => Ok(value.to_string()),
        EditorHostValue::I64(value) => Ok(value.to_string()),
        EditorHostValue::U64(value) => Ok(value.to_string()),
        EditorHostValue::F64(value) => Ok(value.to_string()),
        EditorHostValue::Object(fields) => {
            let kind = object_string_field(fields, "kind")
                .ok_or_else(|| "Property value object requires field 'kind'.".to_string())?;
            match kind.as_str() {
                "Null" => Ok(String::new()),
                "Bool" => object_bool_field(fields, "boolValue")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Bool property value requires 'boolValue'.".to_string()),
                "Int64" => object_i64_field(fields, "int64Value")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Int64 property value requires 'int64Value'.".to_string()),
                "Double" => object_f64_field(fields, "doubleValue")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Double property value requires 'doubleValue'.".to_string()),
                "String" | "Enum" => object_string_field(fields, "textValue")
                    .ok_or_else(|| format!("{kind} property value requires 'textValue'.")),
                "Vector2" => vector_edit_string(fields, "vector2Value", 2),
                "Vector3" => vector_edit_string(fields, "vector3Value", 3),
                "Vector4" => vector_edit_string(fields, "vector4Value", 4),
                "Quaternion" => vector_edit_string(fields, "quaternionValue", 4),
                "Color" => vector_edit_string(fields, "colorValue", 4),
                "Node" => object_string_field(fields, "nodeValue")
                    .ok_or_else(|| "Node property value requires 'nodeValue'.".to_string()),
                "Asset" => object_string_field(fields, "assetValue")
                    .ok_or_else(|| "Asset property value requires 'assetValue'.".to_string()),
                _ => Err(format!("Unsupported property value kind '{kind}'.")),
            }
        }
        _ => Err("Unsupported property value argument.".to_string()),
    }
}

fn vector_edit_string(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
    expected_len: usize,
) -> Result<String, String> {
    let Some(EditorHostValue::List(values)) = fields.get(name) else {
        return Err(format!("Vector property value requires '{name}'."));
    };
    if values.len() != expected_len {
        return Err(format!(
            "Vector property value '{name}' requires {expected_len} numbers."
        ));
    }
    values
        .iter()
        .map(|value| {
            value
                .as_f64()
                .map(|value| value.to_string())
                .ok_or_else(|| format!("Vector property value '{name}' contains a non-number."))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|values| values.join(" "))
}

fn script_name_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    optional_string_arg(request, "script").ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires string argument 'script'.", request.api),
        )
    })
}

/// The C# scripts attached to all of `targets` (intersection by script key),
/// each as `{ scriptType, fields }`. Scripts serialize separately from native
/// components, so the inspector context exposes them under their own key.
fn node_scripts_value(snapshot: &EditorPanelSnapshot, targets: &[String]) -> EditorHostValue {
    let target_nodes: Vec<&Node> = targets
        .iter()
        .filter_map(|id| snapshot.nodes.iter().find(|node| node.id == *id))
        .collect();
    let Some((first, rest)) = target_nodes.split_first() else {
        return EditorHostValue::List(Vec::new());
    };
    let scripts = first
        .scripts
        .iter()
        .filter(|(name, _)| {
            rest.iter()
                .all(|node| node.scripts.contains_key(name.as_str()))
        })
        .map(|(name, fields)| script_state_value(snapshot, name, fields))
        .collect();
    EditorHostValue::List(scripts)
}

/// One attached script's inspector payload for the Inspect route. Carries the raw
/// serialized table (`fields`) as before, plus the descriptor-driven model so a
/// headless agent reads back exactly what the UI renders: `manifestKnown` plus a
/// `properties` list of `{schema, value}` for each editor-visible manifest field
/// (value from the table, falling back to the descriptor default), mirroring the
/// component-property shape. A script with no manifest entry reports
/// `manifestKnown: false` and an empty `properties` list (the UI shows a notice).
fn script_state_value(
    snapshot: &EditorPanelSnapshot,
    script_name: &str,
    fields: &toml::Value,
) -> EditorHostValue {
    let behavior = snapshot
        .script_behaviors
        .iter()
        .find(|behavior| behavior.simple_name == script_name || behavior.full_name == script_name);
    let table = fields.as_table();
    let properties = behavior
        .map(|behavior| {
            behavior
                .fields
                .iter()
                .filter(|field| field.visibility.editor_visible)
                .map(|field| {
                    let value = property_value_for_field(
                        &field.ty,
                        table.and_then(|table| table.get(&field.name)),
                        field.default_value.as_ref(),
                    );
                    object([("schema", property_schema_value(field)), ("value", value)])
                })
                .collect()
        })
        .unwrap_or_default();
    object([
        (
            "scriptType",
            EditorHostValue::String(script_name.to_string()),
        ),
        ("manifestKnown", EditorHostValue::Bool(behavior.is_some())),
        ("fields", toml_to_host_value(fields)),
        ("properties", EditorHostValue::List(properties)),
    ])
}

/// Convert a TOML value (a node's serialized script/component fields) into the
/// host value model for transport over the dispatch protocol.
fn toml_to_host_value(value: &toml::Value) -> EditorHostValue {
    match value {
        toml::Value::String(value) => EditorHostValue::String(value.clone()),
        toml::Value::Integer(value) => EditorHostValue::I64(*value),
        toml::Value::Float(value) => EditorHostValue::F64(*value),
        toml::Value::Boolean(value) => EditorHostValue::Bool(*value),
        toml::Value::Datetime(value) => EditorHostValue::String(value.to_string()),
        toml::Value::Array(items) => {
            EditorHostValue::List(items.iter().map(toml_to_host_value).collect())
        }
        toml::Value::Table(table) => EditorHostValue::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_host_value(value)))
                .collect(),
        ),
    }
}

fn f64_values(values: Vec<f64>) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}
