use crate::host::object_string_field;
use crate::session::InspectorEditorDescriptor;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(super) fn node_targets_arg(
    request: &EditorHostRequest,
) -> Result<Vec<String>, EditorHostResponse> {
    match (
        request.arguments.get("node"),
        request.arguments.get("nodes"),
    ) {
        (Some(_), Some(_)) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' accepts either 'node' or 'nodes', not both.",
                request.api
            ),
        )),
        (Some(EditorHostValue::String(node)), None) if !node.is_empty() => Ok(vec![node.clone()]),
        (Some(_), None) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires 'node' to be a non-empty string.",
                request.api
            ),
        )),
        (None, Some(EditorHostValue::List(nodes))) if nodes.is_empty() => {
            Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires 'nodes' not to be empty.", request.api),
            ))
        }
        (None, Some(EditorHostValue::List(nodes))) => nodes
            .iter()
            .map(|node| {
                node.as_str()
                    .filter(|node| !node.is_empty())
                    .map(str::to_string)
                    .ok_or_else(|| {
                        EditorHostResponse::error(
                            EditorHostErrorKind::InvalidArguments,
                            format!(
                                "Route '{}' requires every 'nodes' item to be a non-empty string.",
                                request.api
                            ),
                        )
                    })
            })
            .collect(),
        (None, Some(_)) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires 'nodes' to be a list.", request.api),
        )),
        (None, None) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires exactly one of 'node' or 'nodes'.",
                request.api
            ),
        )),
    }
}

pub(super) fn component_type_arg(
    request: &EditorHostRequest,
) -> Result<String, EditorHostResponse> {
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

pub(super) fn property_path_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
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

pub(super) fn inspector_editor_descriptor_arg(
    request: &EditorHostRequest,
) -> Result<InspectorEditorDescriptor, EditorHostResponse> {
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
    Ok(InspectorEditorDescriptor {
        id,
        component_type,
        display_name,
        priority,
    })
}
