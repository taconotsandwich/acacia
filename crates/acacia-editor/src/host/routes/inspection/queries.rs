//! Inspection queries answered from a published snapshot.
//!
//! These live inside the inspection route module rather than beside the other
//! snapshot answers because the schema, script and registry value shapers they
//! reuse are module-private to inspection by architectural contract.
//! [`crate::host::queries`] fans out to [`answer`] and never sees a session.

use std::collections::HashSet;

use acacia_editor_protocol::routes::InspectionRoute;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use super::args::{component_type_arg, node_targets_arg, property_path_arg};
use super::registry::inspector_editor_descriptor_value;
use super::schema::{
    attached_component_descriptors, component_descriptor, component_schema_value,
    inspector_context_value, missing_component_manifest_response, property_reference_value,
    property_value_for_field,
};
use super::scripts::node_scripts_value;
use crate::host::{object, string_arg};
use crate::state::{EditorPanelSnapshot, EditorStateError};

pub(in crate::host) fn answer(
    snapshot: &EditorPanelSnapshot,
    route: InspectionRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    Some(match route {
        InspectionRoute::InspectionInspectorInspect => inspect(snapshot, request),
        InspectionRoute::InspectionInspectorGetComponentSchemas => {
            component_schemas(snapshot, request)
        }
        InspectionRoute::InspectionInspectorGetAttachableComponents => {
            attachable_components(snapshot, request)
        }
        InspectionRoute::InspectionInspectorGetAttachableScripts => {
            attachable_scripts(snapshot, request)
        }
        InspectionRoute::InspectionInspectorEditorRegistryGetRegisteredEditors => {
            registered_editors(snapshot)
        }
        InspectionRoute::InspectionInspectorGetValue => inspector_get_value(snapshot, request),
        _ => return None,
    })
}

pub(in crate::host) fn inspect(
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
    let mut context = if snapshot.component_manifest_available {
        inspector_context_value(snapshot, &targets)
    } else {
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
    };
    // Attached C# scripts live in a separate table from native components;
    // surface them so an agent can read back what AttachScript wrote.
    if let EditorHostValue::Object(ref mut fields) = context {
        fields.insert(
            "scripts".to_string(),
            node_scripts_value(snapshot, &targets),
        );
        // Surface any registered custom inspector editors (OnInspectorGUI) so
        // the UI can render one in place of the generated fields for a
        // matching component. Each editor carries its target
        // `componentType.stableId`; the per-component schema this route
        // returns carries the same id, so the UI matches them up.
        fields.insert(
            "customEditors".to_string(),
            EditorHostValue::List(
                snapshot
                    .inspector_editors
                    .iter()
                    .cloned()
                    .map(inspector_editor_descriptor_value)
                    .collect(),
            ),
        );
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
        .filter(|behavior| !attached.contains(behavior.full_name.as_str()))
        .map(|behavior| behavior.full_name.clone())
        .collect();
    names.sort();
    names.dedup();
    EditorHostResponse::success(Some(EditorHostValue::List(
        names.into_iter().map(EditorHostValue::String).collect(),
    )))
}

pub(in crate::host) fn registered_editors(snapshot: &EditorPanelSnapshot) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::List(
        snapshot
            .inspector_editors
            .iter()
            .cloned()
            .map(inspector_editor_descriptor_value)
            .collect(),
    )))
}

fn missing_node_response(node_id: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        format!("Node '{node_id}' was not found."),
    )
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
    if !snapshot.component_manifest_available {
        return missing_component_manifest_response();
    }
    let Some(descriptor) = component_descriptor(&snapshot.component_descriptors, &component) else {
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
        .and_then(acacia_binary::Value::as_table)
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
        return reference_value(snapshot, &entity, &descriptor.name, &path);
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

fn reference_value(
    snapshot: &EditorPanelSnapshot,
    entity: &str,
    component: &str,
    path: &str,
) -> EditorHostResponse {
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
