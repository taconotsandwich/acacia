use std::collections::BTreeMap;

use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api,
};

use crate::{
    asset_tree::join_asset_folder,
    host::{
        EditorHost,
        route_args::{object_field, object_string_field, string_arg},
        values::command_response,
    },
    session::{CustomOperation, EditorSession},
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
    let kind = object_string_field(fields, "kind").ok_or_else(|| invalid("An editor operation kind is required."))?;
    let label = object_string_field(fields, "label")
        .filter(|label| !label.trim().is_empty())
        .ok_or_else(|| invalid("An editor operation label must not be empty."))?;
    Ok(Operation { fields, kind, label })
}

pub(super) fn edit_request(
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    previous: bool,
) -> Result<EditorHostRequest, EditorHostResponse> {
    let value = if previous { "previousValue" } else { "newValue" };
    let name = if previous { "previousName" } else { "newName" };
    let index = if previous {
        "previousSiblingIndex"
    } else {
        "newSiblingIndex"
    };
    let (api, arguments): (&str, &[(&str, &str)]) = match kind {
        "CreateNode" => (api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE, &[("options", "options")]),
        "DeleteNode" => (
            api::EDITOR_SESSION_WORLD_NODES_DELETE,
            &[("node", "node"), ("options", "options")],
        ),
        "RenameNode" => (
            api::EDITOR_SESSION_WORLD_NODES_RENAME,
            &[("node", "node"), ("name", name)],
        ),
        "ReparentNode" => (
            api::EDITOR_SESSION_WORLD_NODES_REPARENT,
            &[("node", "node"), ("newParent", "newParent"), ("options", "options")],
        ),
        "ReorderNode" => (
            api::EDITOR_SESSION_WORLD_NODES_REORDER,
            &[("node", "node"), ("siblingIndex", index)],
        ),
        "SetNodeEnabled" => (
            api::EDITOR_SESSION_WORLD_NODES_SET_ENABLED,
            &[("node", "node"), ("enabled", value)],
        ),
        "SetTransform2D" => (
            api::EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM2D,
            &[("node", "node"), ("transform", value)],
        ),
        "SetTransform3D" => (
            api::EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM3D,
            &[("node", "node"), ("transform", value)],
        ),
        "AttachComponent" => (
            api::EDITOR_SESSION_INSPECTOR_ATTACH_COMPONENT,
            &[("node", "node"), ("componentType", "componentType")],
        ),
        "RemoveComponent" => (
            api::EDITOR_SESSION_INSPECTOR_REMOVE_COMPONENT,
            &[("node", "node"), ("componentType", "componentType")],
        ),
        "SetProperty" => (
            api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
            &[
                ("node", "node"),
                ("componentType", "componentType"),
                ("path", "path"),
                ("value", value),
            ],
        ),
        "RenameAsset" => (
            api::EDITOR_SESSION_ASSETS_RENAME,
            &[("id", "asset"), ("newName", "newName")],
        ),
        "MoveAsset" => (
            api::EDITOR_SESSION_ASSETS_MOVE,
            &[("id", "asset"), ("targetFolder", "newFolder")],
        ),
        "DeleteAsset" => (api::EDITOR_SESSION_ASSETS_DELETE, &[("id", "asset")]),
        "SetAssetLabels" => (
            api::EDITOR_SESSION_ASSETS_SET_LABELS,
            &[("id", "asset"), ("labels", "newLabels")],
        ),
        "CreateFolder" => (
            api::EDITOR_SESSION_ASSETS_CREATE_FOLDER,
            &[("parent", "parent"), ("name", "name")],
        ),
        "DeleteFolder" => (api::EDITOR_SESSION_ASSETS_DELETE_FOLDER, &[("path", "path")]),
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

/// What executing an operation runs: a route, or for an import, the
/// session's own import, which runs before it answers wherever the session
/// is hosted.
enum Edit {
    Route(EditorHostRequest),
    Import { path: String, force: bool },
    Reimport { asset: String },
    Custom(CustomOperation),
}

/// The commands a `Custom` operation names, with the arguments both take.
fn custom_operation(fields: &BTreeMap<String, EditorHostValue>) -> Result<CustomOperation, EditorHostResponse> {
    let arguments = match fields.get("arguments") {
        None | Some(EditorHostValue::Null) => BTreeMap::new(),
        Some(value) => object_field(value)
            .ok_or_else(|| invalid("Custom operation arguments must be an object of strings."))?
            .iter()
            .map(|(name, value)| match value {
                EditorHostValue::String(value) => Ok((name.clone(), value.clone())),
                _ => Err(invalid(format!("Custom operation argument '{name}' must be a string."))),
            })
            .collect::<Result<_, _>>()?,
    };
    Ok(CustomOperation {
        apply: required_string(fields, "Custom", "applyCommandId")?,
        revert: required_string(fields, "Custom", "revertCommandId")?,
        arguments,
    })
}

fn required_string(
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    name: &str,
) -> Result<String, EditorHostResponse> {
    object_string_field(fields, name).ok_or_else(|| invalid(format!("Editor operation '{kind}' requires '{name}'.")))
}

fn edit(fields: &BTreeMap<String, EditorHostValue>, kind: &str) -> Result<Edit, EditorHostResponse> {
    match kind {
        "ImportAsset" => {
            let path = required_string(fields, kind, "sourcePath")?;
            let force = fields
                .get("options")
                .and_then(object_field)
                .and_then(|options| options.get("force"))
                .and_then(EditorHostValue::as_bool)
                .unwrap_or(false);
            Ok(Edit::Import { path, force })
        }
        "ReimportAsset" => required_string(fields, kind, "asset").map(|asset| Edit::Reimport { asset }),
        "Custom" => custom_operation(fields).map(Edit::Custom),
        _ => edit_request(fields, kind, false).map(Edit::Route),
    }
}

pub(super) fn execute(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Operation { fields, kind, label } = match fields(request) {
        Ok(operation) => operation,
        Err(response) => return response,
    };
    let edit = match edit(fields, &kind) {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    let scope = session.begin_operation_scope(&label);
    let mut response = match edit {
        Edit::Route(request) => dispatch_edit(session, request),
        Edit::Import { path, force } => command_response(session.import_assets(&[path], force).0, None),
        Edit::Reimport { asset } => command_response(session.reimport_asset(&asset), None),
        Edit::Custom(operation) => command_response(session.execute_custom_operation(&label, operation), None),
    };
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

pub(super) fn record(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Operation { fields, kind, label } = match fields(request) {
        Ok(operation) => operation,
        Err(response) => return response,
    };
    let recorded = match kind.as_str() {
        "Custom" => match custom_operation(fields) {
            Ok(operation) => session.record_custom_operation(&label, operation),
            Err(response) => return response,
        },
        "CreateFolder" => match (
            required_string(fields, &kind, "parent"),
            required_string(fields, &kind, "name"),
        ) {
            (Ok(parent), Ok(name)) => session.record_asset_folder(&join_asset_folder(&parent, &name), true, &label),
            (Err(response), _) | (_, Err(response)) => return response,
        },
        "DeleteFolder" => match required_string(fields, &kind, "path") {
            Ok(path) => session.record_asset_folder(&path, false, &label),
            Err(response) => return response,
        },
        "RenameNode" | "ReorderNode" | "SetNodeEnabled" | "SetTransform2D" | "SetTransform3D" | "SetProperty"
        | "AttachComponent" => return record_world_edit(session, fields, &kind, &label),
        _ => {
            return invalid(format!(
                "Record cannot rebuild the undo of editor operation '{kind}' from its data: {}.",
                missing_inverse(&kind)
            ));
        }
    };
    command_response(recorded, None)
}

/// What the data of an operation of `kind` lacks to rebuild its undo.
fn missing_inverse(kind: &str) -> &'static str {
    match kind {
        "CreateNode" => "it does not name the node it made",
        "DeleteNode" => "it does not hold the nodes it deleted",
        "ReparentNode" => "it does not hold the node's former sibling index and transform",
        "RemoveComponent" => "it does not hold the values of the component it removed",
        "ImportAsset" | "ReimportAsset" | "RenameAsset" | "MoveAsset" | "DeleteAsset" | "SetAssetLabels" => {
            "it does not hold the import generation the edit left"
        }
        _ => "the kind is unknown",
    }
}

/// Record a world edit already applied: undo it on a detached copy of the
/// session, redo it there, and keep the step when the redo lands where the
/// session is.
fn record_world_edit(
    session: &mut EditorSession,
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    label: &str,
) -> EditorHostResponse {
    let inverse = if kind == "AttachComponent" {
        edit_request(fields, kind, false).map(|mut request| {
            request.api = api::EDITOR_SESSION_INSPECTOR_REMOVE_COMPONENT.to_string();
            request
        })
    } else {
        edit_request(fields, kind, true)
    };
    let undo = match inverse {
        Ok(edit) => edit,
        Err(response) => return response,
    };
    let redo = match edit_request(fields, kind, false) {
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
    command_response(session.record_applied_world_edit(label, &previous, &draft), None)
}

fn dispatch_edit(session: &mut EditorSession, request: EditorHostRequest) -> EditorHostResponse {
    // An operation names its target; rename and delete must not introduce
    // a selection command before validating the edit.
    let result = match request.api.as_str() {
        api::EDITOR_SESSION_WORLD_NODES_RENAME => match (string_arg(&request, "node"), string_arg(&request, "name")) {
            (Ok(node), Ok(name)) => session.rename_node(&node, &name),
            (Err(response), _) | (_, Err(response)) => return response,
        },
        api::EDITOR_SESSION_WORLD_NODES_DELETE => {
            let node = match string_arg(&request, "node") {
                Ok(node) => node,
                Err(response) => return response,
            };
            let keep_children = request
                .arguments
                .get("options")
                .and_then(object_field)
                .and_then(|options| options.get("keepChildren"))
                .and_then(EditorHostValue::as_bool);
            match keep_children {
                Some(true) => session.delete_node_keeping_children(&node),
                Some(false) => session.delete_nodes(&[&node]),
                None => return invalid("DeleteNode requires options.keepChildren."),
            }
        }
        _ => return EditorHost::new().dispatch(session, request),
    };
    command_response(result, None)
}
