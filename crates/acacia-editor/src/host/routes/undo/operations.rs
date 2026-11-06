use std::collections::BTreeMap;

use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api,
};

use crate::{
    host::{EditorHost, command_response, object_field, object_string_field, string_arg},
    session::EditorSession,
};

struct Operation<'a> {
    fields: &'a BTreeMap<String, EditorHostValue>,
    kind: String,
    label: String,
}

pub(super) fn invalid(message: impl Into<String>) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}

fn fields(request: &EditorHostRequest) -> Result<Operation<'_>, EditorHostResponse> {
    let fields = request
        .arguments
        .get("operation")
        .and_then(object_field)
        .ok_or_else(|| invalid("An editor operation object is required."))?;
    let kind = object_string_field(fields, "kind")
        .ok_or_else(|| invalid("An editor operation kind is required."))?;
    let label = object_string_field(fields, "label")
        .filter(|label| !label.trim().is_empty())
        .ok_or_else(|| invalid("An editor operation label must not be empty."))?;
    Ok(Operation {
        fields,
        kind,
        label,
    })
}

pub(super) fn edit_request(
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    previous: bool,
) -> Result<EditorHostRequest, EditorHostResponse> {
    let value = if previous {
        "previousValue"
    } else {
        "newValue"
    };
    let name = if previous { "previousName" } else { "newName" };
    let index = if previous {
        "previousSiblingIndex"
    } else {
        "newSiblingIndex"
    };
    let (api, arguments): (&str, &[(&str, &str)]) = match kind {
        "CreateNode" => (
            api::WORLD_WORLD_NODES_CREATE_NODE,
            &[("options", "options")],
        ),
        "DeleteNode" => {
            let options = fields
                .get("options")
                .and_then(object_field)
                .ok_or_else(|| invalid("DeleteNode requires options.keepChildren."))?;
            if options
                .get("keepChildren")
                .and_then(EditorHostValue::as_bool)
                != Some(false)
            {
                return Err(invalid(
                    "DeleteNode with KeepChildren is not supported by the undo command host.",
                ));
            }
            (api::WORLD_WORLD_NODES_DELETE, &[("node", "node")])
        }
        "RenameNode" => (
            api::WORLD_WORLD_NODES_RENAME,
            &[("node", "node"), ("name", name)],
        ),
        "ReparentNode" => {
            let options = fields
                .get("options")
                .and_then(object_field)
                .ok_or_else(|| invalid("ReparentNode requires options."))?;
            if object_string_field(options, "mode").as_deref() != Some("KeepLocalTransform")
                || options
                    .get("siblingIndex")
                    .is_some_and(|value| !matches!(value, EditorHostValue::Null))
            {
                return Err(invalid(
                    "Undo ReparentNode currently requires KeepLocalTransform and no sibling index.",
                ));
            }
            (
                api::WORLD_WORLD_NODES_REPARENT,
                &[("node", "node"), ("newParent", "newParent")],
            )
        }
        "ReorderNode" => (
            api::WORLD_WORLD_NODES_REORDER,
            &[("node", "node"), ("siblingIndex", index)],
        ),
        "SetNodeEnabled" => (
            api::WORLD_WORLD_NODES_SET_ENABLED,
            &[("node", "node"), ("enabled", value)],
        ),
        "SetTransform2D" => (
            api::WORLD_WORLD_NODES_SET_TRANSFORM2_D,
            &[("node", "node"), ("transform", value)],
        ),
        "SetTransform3D" => (
            api::WORLD_WORLD_NODES_SET_TRANSFORM3_D,
            &[("node", "node"), ("transform", value)],
        ),
        "AttachComponent" => (
            api::INSPECTION_INSPECTOR_ATTACH_COMPONENT,
            &[("node", "node"), ("componentType", "componentType")],
        ),
        "RemoveComponent" => (
            api::INSPECTION_INSPECTOR_REMOVE_COMPONENT,
            &[("node", "node"), ("componentType", "componentType")],
        ),
        "SetProperty" => (
            api::INSPECTION_INSPECTOR_SET_VALUE,
            &[
                ("node", "node"),
                ("componentType", "componentType"),
                ("path", "path"),
                ("value", value),
            ],
        ),
        "RenameAsset" => (
            api::ASSETS_EDITOR_ASSETS_RENAME,
            &[("id", "asset"), ("newName", "newName")],
        ),
        "MoveAsset" => (
            api::ASSETS_EDITOR_ASSETS_MOVE,
            &[("id", "asset"), ("targetFolder", "newFolder")],
        ),
        "DeleteAsset" => (api::ASSETS_EDITOR_ASSETS_DELETE, &[("id", "asset")]),
        "SetAssetLabels" => (
            api::ASSETS_EDITOR_ASSETS_SET_LABELS,
            &[("id", "asset"), ("labels", "newLabels")],
        ),
        _ => {
            return Err(invalid(format!(
                "Editor operation '{kind}' has no complete undo command implementation."
            )));
        }
    };
    let mut request = EditorHostRequest::new(api);
    for (target, source) in arguments {
        let value = fields
            .get(*source)
            .cloned()
            .ok_or_else(|| invalid(format!("Editor operation '{kind}' requires '{source}'.")))?;
        if *target != "newParent" || !matches!(value, EditorHostValue::Null) {
            request.arguments.insert((*target).to_string(), value);
        }
    }
    Ok(request)
}

pub(super) fn execute(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Operation {
        fields,
        kind,
        label,
    } = match fields(request) {
        Ok(operation) => operation,
        Err(response) => return response,
    };
    let edit = match edit_request(fields, &kind, false) {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    let scope = session.begin_operation_scope(&label);
    let mut response = dispatch_edit(session, edit);
    let ended = session.end_operation_scope(scope);
    debug_assert!(ended.is_success());
    if response.is_success() {
        response.value = None;
        if !response.refresh_hints.iter().any(|hint| hint == "History") {
            response.refresh_hints.push("History".into());
        }
    }
    response
}

pub(super) fn record(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Operation {
        fields,
        kind,
        label,
    } = match fields(request) {
        Ok(operation) => operation,
        Err(response) => return response,
    };
    if !matches!(
        kind.as_str(),
        "RenameNode"
            | "ReorderNode"
            | "SetNodeEnabled"
            | "SetTransform2D"
            | "SetTransform3D"
            | "SetProperty"
    ) {
        return invalid(format!(
            "Record cannot reconstruct a complete inverse for editor operation '{kind}'."
        ));
    }
    let undo = match edit_request(fields, &kind, true) {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    let redo = match edit_request(fields, &kind, false) {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    let mut draft = session.detached_edit_state();
    let response = EditorHost::new().dispatch(&mut draft, undo);
    if !response.is_success() {
        return response;
    }
    let previous = draft.detached_edit_state();
    let response = EditorHost::new().dispatch(&mut draft, redo);
    if !response.is_success() {
        return response;
    }
    command_response(
        session.record_applied_world_edit(&label, &previous, &draft),
        None,
    )
}

fn dispatch_edit(session: &mut EditorSession, request: EditorHostRequest) -> EditorHostResponse {
    // An operation names its target; rename and delete must not introduce
    // a selection command before validating the edit.
    let result = match request.api.as_str() {
        api::WORLD_WORLD_NODES_RENAME => {
            match (string_arg(&request, "node"), string_arg(&request, "name")) {
                (Ok(node), Ok(name)) => session.rename_node(&node, &name),
                (Err(response), _) | (_, Err(response)) => return response,
            }
        }
        api::WORLD_WORLD_NODES_DELETE => match string_arg(&request, "node") {
            Ok(node) => session.delete_nodes(&[&node]),
            Err(response) => return response,
        },
        _ => return EditorHost::new().dispatch(session, request),
    };
    command_response(result, None)
}
