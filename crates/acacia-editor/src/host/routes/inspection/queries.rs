//! Inspection queries answered from a published snapshot.
//!
//! These live inside the inspection route module rather than beside the other
//! snapshot answers because the schema, script and registry value shapers they
//! reuse are module-private to inspection by architectural contract.
//! [`crate::host::queries`] fans out to [`answer`] and never sees a session.

use std::collections::HashSet;

use acacia_editor_protocol::routes::InspectionRoute;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

use super::args::{component_type_arg, component_type_value, node_targets_arg, property_path_arg, property_path_value};
use super::schema::{
    attached_component_descriptors, component_descriptor, component_schema_value, inspector_context_value,
    missing_component_manifest_response, property_reference_value, property_value_for_component_field,
};
use super::script_values::{script_of, script_value};
use super::scripts::node_scripts_value;
use crate::host::{route_args::string_arg, values::object};
use crate::state::{EditorPanelSnapshot, EditorStateError};

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: InspectionRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        InspectionRoute::InspectionInspectorInspect => inspect(snapshot, request),
        InspectionRoute::InspectionInspectorGetComponentSchemas => component_schemas(snapshot, request),
        InspectionRoute::InspectionInspectorGetAttachableComponents => attachable_components(snapshot, request),
        InspectionRoute::InspectionInspectorGetAttachableScripts => attachable_scripts(snapshot, request),
        InspectionRoute::InspectionInspectorGetValue => inspector_get_value(snapshot, request),
        InspectionRoute::InspectionInspectorGetValues => inspector_get_values(snapshot, request),
        _ => return None,
    })
}

pub(in crate::host) fn inspect(snapshot: &EditorPanelSnapshot, request: &EditorHostRequest) -> EditorHostResponse {
    let targets = match node_targets_arg(request) {
        Ok(targets) => targets,
        Err(response) => return response,
    };
    for target in &targets {
        if !snapshot.nodes.iter().any(|node| node.id == *target) {
            return missing_node_response(target);
        }
    }
    let mut context = if snapshot.component_manifest_available {
        inspector_context_value(snapshot, &targets)
    } else {
        object([
            (
                "nodes",
                EditorHostValue::List(targets.iter().cloned().map(EditorHostValue::String).collect()),
            ),
            ("components", EditorHostValue::List(Vec::new())),
            ("revision", EditorHostValue::U64(snapshot.nodes.revision())),
        ])
    };
    // Attached C# scripts live in a separate table from native components;
    // surface them so an agent can read back what AttachScript wrote.
    if let EditorHostValue::Object(ref mut fields) = context {
        fields.insert("scripts".to_string(), node_scripts_value(snapshot, &targets));
    }
    EditorHostResponse::success(Some(context))
}

pub(in crate::host) fn component_schemas(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let entity = match string_arg(request, "node") {
        Ok(entity) => entity,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return missing_node_response(&entity);
    };
    let schemas = attached_component_descriptors(node, &snapshot.component_descriptors)
        .into_iter()
        .map(component_schema_value)
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
}

pub(in crate::host) fn attachable_components(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let entity = match string_arg(request, "node") {
        Ok(entity) => entity,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return missing_node_response(&entity);
    };
    let schemas = snapshot
        .component_descriptors
        .iter()
        .filter(|descriptor| {
            descriptor.classification.authoring
                && !descriptor.classification.hidden
                && !node.components.contains_key(&descriptor.name)
        })
        .map(component_schema_value)
        .collect();
    EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
}

pub(in crate::host) fn attachable_scripts(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let entity = match string_arg(request, "node") {
        Ok(entity) => entity,
        Err(response) => return response,
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return missing_node_response(&entity);
    };
    let attached: HashSet<&str> = node.scripts.keys().map(String::as_str).collect();
    let mut names: Vec<String> = snapshot
        .script_behaviors
        .iter()
        .filter(|behavior| !attached.iter().any(|name| behavior.is_named(name)))
        .map(|behavior| behavior.full_name.clone())
        .collect();
    names.sort();
    names.dedup();
    EditorHostResponse::success(Some(EditorHostValue::List(
        names.into_iter().map(EditorHostValue::String).collect(),
    )))
}

fn missing_node_response(node_id: &str) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, format!("Node '{node_id}' was not found."))
}

/// Read one component property from the published snapshot.
///
/// Reference-typed fields resolve through the serialized-reference roles the
/// inspector state publishes alongside the expanded nodes, so this needs no
/// session to walk the field-map metadata itself.
pub(in crate::host) fn inspector_get_value(
    snapshot: &EditorPanelSnapshot,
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
    match read_property_value(snapshot, &entity, &component, &path) {
        Ok(value) => EditorHostResponse::success(Some(value)),
        Err(response) => response,
    }
}

pub(in crate::host) fn inspector_get_values(
    snapshot: &EditorPanelSnapshot,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let targets = match node_targets_arg(request) {
        Ok(targets) => targets,
        Err(response) => return response,
    };
    for target in &targets {
        if !snapshot.nodes.iter().any(|node| node.id == *target) {
            return missing_node_response(target);
        }
    }
    let Some(EditorHostValue::List(items)) = request.arguments.get("queries") else {
        return EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires list argument 'queries'.", request.api),
        );
    };
    let mut results = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let EditorHostValue::Object(fields) = item else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires queries[{index}] to be an object.", request.api),
            );
        };
        let Some(component) = fields
            .get("componentType")
            .and_then(component_type_value)
            .filter(|value| !value.is_empty())
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires queries[{index}].componentType to be non-empty.",
                    request.api
                ),
            );
        };
        let Some(path) = fields
            .get("path")
            .and_then(property_path_value)
            .filter(|value| !value.is_empty())
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires queries[{index}].path to be non-empty.",
                    request.api
                ),
            );
        };
        let mut values = Vec::with_capacity(targets.len());
        for target in &targets {
            match read_property_value(snapshot, target, &component, &path) {
                Ok(value) => values.push(value),
                Err(response) => return response,
            }
        }
        let first = values.first().cloned().unwrap_or(EditorHostValue::Null);
        let has_multiple_values = values.iter().any(|value| value != &first);
        results.push(object([
            ("value", first),
            ("hasMultipleValues", has_multiple_values.into()),
        ]));
    }
    EditorHostResponse::success(Some(object([
        ("revision", EditorHostValue::U64(snapshot.nodes.revision())),
        ("values", EditorHostValue::List(results)),
    ])))
}

fn read_property_value(
    snapshot: &EditorPanelSnapshot,
    entity: &str,
    component: &str,
    path: &str,
) -> Result<EditorHostValue, EditorHostResponse> {
    if let Some(script) = script_of(snapshot, component) {
        let response = script_value(snapshot, entity, script, path);
        return if response.error.is_some() {
            Err(response)
        } else {
            Ok(response.value.unwrap_or(EditorHostValue::Null))
        };
    }
    if !snapshot.component_manifest_available {
        return Err(missing_component_manifest_response());
    }
    let Some(descriptor) = component_descriptor(&snapshot.component_descriptors, component) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Component '{component}' is not in the descriptor manifest."),
        ));
    };
    let root = path.split(['.', '[']).next().unwrap_or(path);
    let Some(field) = descriptor.fields.iter().find(|field| field.name == root) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Component '{}' has no field '{root}'.", descriptor.name),
        ));
    };
    let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Node '{entity}' was not found."),
        ));
    };
    let Some(table) = node
        .components
        .get(&descriptor.name)
        .and_then(acacia_binary::Value::as_table)
    else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Component '{}' is not attached to node '{entity}'.", descriptor.name),
        ));
    };
    if field.ty.contains_reference() {
        let response = reference_value(snapshot, entity, &descriptor.name, path);
        return if response.error.is_some() {
            Err(response)
        } else {
            Ok(response.value.unwrap_or(EditorHostValue::Null))
        };
    }
    if path != root {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Component '{}' has no scalar field '{path}'.", descriptor.name),
        ));
    }
    Ok(property_value_for_component_field(
        &field.ty,
        table.get(&field.name),
        field.default_value.as_ref(),
        Some(&node.refs),
    ))
}

fn reference_value(snapshot: &EditorPanelSnapshot, entity: &str, component: &str, path: &str) -> EditorHostResponse {
    let missing_role = || {
        EditorStateError::InvalidComponentInput {
            component: component.to_string(),
            field: path.to_string(),
            value: String::new(),
            message: "field-map metadata has no serialized-reference role at this path".to_string(),
        }
        .to_string()
    };
    let value = snapshot
        .component_reference_values
        .iter()
        .find(|entry| entry.node_id == entity && entry.component == component)
        .map_or_else(
            || Err(missing_role()),
            |entry| match &entry.values {
                Ok(values) => values
                    .iter()
                    .find(|(role_path, _)| role_path == path)
                    .map(|(_, value)| value.clone())
                    .ok_or_else(missing_role),
                Err(error) => Err(error.clone()),
            },
        );
    match value {
        Ok(value) => EditorHostResponse::success(Some(property_reference_value(
            value.reference_id,
            value.concrete_type_id,
            &value.declared_type,
        ))),
        Err(error) => EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Reference value unavailable: {error}"),
        ),
    }
}
