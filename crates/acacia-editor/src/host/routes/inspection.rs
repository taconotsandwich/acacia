#[path = "inspection/schema.rs"]
mod schema;

use schema::{
    attached_component_descriptors, component_descriptor, component_schema_value,
    inspector_context_value, missing_component_manifest_response, property_schema_value,
    property_value_for_field, property_value_to_edit_string,
};

use crate::{
    host::{
        bool_arg, command_response, object, object_string_field, optional_string_arg,
        request_number, string_arg, EditorHost, EditorHostErrorKind, EditorHostRequest,
        EditorHostResponse, EditorHostValue,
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
