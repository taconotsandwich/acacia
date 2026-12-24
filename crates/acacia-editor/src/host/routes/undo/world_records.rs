//! Record of a world edit already applied. Each kind rebuilds the world
//! before the edit on a detached copy of the session, redoes the edit there
//! and keeps the step when the redo lands where the session is.

use std::collections::BTreeMap;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api};

use crate::host::{
    route_args::{object_field, object_string_field},
    values::{command_response, node_snapshot_from_value},
};
use crate::session::{EditorCommandStatus, EditorSession};
use crate::state::NodeSnapshot;

use super::operations::{dispatch_edit, edit_request, invalid, not_applied, required_string};

/// How the world before an edit comes back on the detached copy.
enum Inverse {
    /// By the route that undoes the edit.
    Route(EditorHostRequest),
    /// The node the edit made goes.
    Created(String),
    /// The snapshot's nodes return where it holds them.
    Nodes(NodeSnapshot),
    /// The component returns to the node as the snapshot holds it.
    Component {
        snapshot: NodeSnapshot,
        node: String,
        component: String,
    },
}

/// Record the world edit `fields` describe, which the session already holds.
pub(super) fn record_world_edit(
    session: &mut EditorSession,
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    label: &str,
) -> EditorHostResponse {
    // The host names a node it makes, so making one again is no redo of a
    // CreateNode: the world the session holds stands for it.
    let redo = match kind {
        "CreateNode" => None,
        _ => match edit_request(fields, kind, false) {
            Ok(redo) => Some(redo),
            Err(response) => return response,
        },
    };
    let inverse = match inverse_of(session, fields, kind, redo.as_ref()) {
        Ok(inverse) => inverse,
        Err(response) => return response,
    };
    let mut draft = session.detached_edit_state();
    let (previous, verified) = match redo {
        None => {
            let verified = draft.detached_edit_state();
            if let Err(response) = undo(&mut draft, inverse) {
                return response;
            }
            (draft, verified)
        }
        Some(redo) => {
            if let Err(response) = undo(&mut draft, inverse) {
                return response;
            }
            let previous = draft.detached_edit_state();
            let response = dispatch_edit(&mut draft, redo);
            if !response.is_success() {
                return response;
            }
            (previous, draft)
        }
    };
    command_response(session.record_applied_world_edit(label, &previous, &verified), None)
}

/// How the world before the edit of `kind` comes back, from what `fields`
/// hold of it.
fn inverse_of(
    session: &mut EditorSession,
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    redo: Option<&EditorHostRequest>,
) -> Result<Inverse, EditorHostResponse> {
    match (kind, redo) {
        ("CreateNode", _) => created_node(session, fields).map(Inverse::Created),
        ("DeleteNode", _) => {
            let node = required_string(fields, kind, "node")?;
            previous_snapshot(fields, kind, &node).map(Inverse::Nodes)
        }
        ("ReparentNode", _) => {
            let node = required_string(fields, kind, "node")?;
            let snapshot = previous_snapshot(fields, kind, &node)?;
            let previous_parent = object_string_field(fields, "previousParent").filter(|parent| !parent.is_empty());
            if snapshot.root().parent_id != previous_parent {
                return Err(invalid(format!(
                    "Editor operation '{kind}' names {} as 'previousParent', and its 'previousSnapshot' holds {}.",
                    parent_label(previous_parent.as_deref()),
                    parent_label(snapshot.root().parent_id.as_deref()),
                )));
            }
            Ok(Inverse::Nodes(snapshot))
        }
        ("RemoveComponent", Some(redo)) => {
            let node = required_string(fields, kind, "node")?;
            let component = session.inspector_component_name_arg(redo)?;
            let holder = session
                .edit_context()
                .state()
                .authored_holder_id(&node)
                .map(str::to_string)
                .ok_or_else(|| not_applied(format!("node '{node}' is not in the world")))?;
            let snapshot = previous_snapshot(fields, kind, &holder)?;
            Ok(Inverse::Component {
                snapshot,
                node,
                component,
            })
        }
        ("AttachComponent", Some(redo)) => {
            let mut request = redo.clone();
            request.api = api::EDITOR_SESSION_INSPECTOR_REMOVE_COMPONENT.to_string();
            Ok(Inverse::Route(request))
        }
        _ => edit_request(fields, kind, true).map(Inverse::Route),
    }
}

fn parent_label(parent: Option<&str>) -> String {
    parent.map_or_else(|| "no parent".to_string(), |parent| format!("node '{parent}'"))
}

/// The node a CreateNode operation names, once the world holds it as the
/// operation's options made it.
fn created_node(
    session: &mut EditorSession,
    fields: &BTreeMap<String, EditorHostValue>,
) -> Result<String, EditorHostResponse> {
    let id = object_string_field(fields, "node")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| invalid("Record of editor operation 'CreateNode' requires 'node': the node the edit made."))?;
    let options = fields
        .get("options")
        .and_then(object_field)
        .ok_or_else(|| invalid("Editor operation 'CreateNode' requires 'options'."))?;
    let snapshot = session.snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .ok_or_else(|| not_applied(format!("node '{id}' is not in the world")))?;
    let disagrees = |member: &str| {
        not_applied(format!(
            "node '{id}' does not have the {member} the operation's options give"
        ))
    };
    let name = object_string_field(options, "name").unwrap_or_default();
    if !name.trim().is_empty() && name.trim() != node.name {
        return Err(disagrees("name"));
    }
    let dimension = acacia_node::engine::node_dimension_as_serialized_key(node.dimension);
    if object_string_field(options, "dimension").as_deref() != Some(dimension) {
        return Err(disagrees("dimension"));
    }
    if object_string_field(options, "parent").filter(|parent| !parent.is_empty()) != node.parent_id {
        return Err(disagrees("parent"));
    }
    Ok(id)
}

/// The snapshot an operation of `kind` carries, which must be of `holder`.
fn previous_snapshot(
    fields: &BTreeMap<String, EditorHostValue>,
    kind: &str,
    holder: &str,
) -> Result<NodeSnapshot, EditorHostResponse> {
    let value = match fields.get("previousSnapshot") {
        None | Some(EditorHostValue::Null) => {
            return Err(invalid(format!(
                "Record of editor operation '{kind}' requires 'previousSnapshot': the capture of the node from \
                 before the edit."
            )));
        }
        Some(value) => value,
    };
    let snapshot = node_snapshot_from_value(value).map_err(|error| {
        invalid(format!(
            "Editor operation '{kind}' has a 'previousSnapshot' that is no node snapshot: {error}."
        ))
    })?;
    if snapshot.root().id != holder {
        return Err(invalid(format!(
            "Editor operation '{kind}' has a 'previousSnapshot' of node '{}', where one of node '{holder}' is \
             required.",
            snapshot.root().id
        )));
    }
    Ok(snapshot)
}

/// Bring the world before the edit back on `draft`.
fn undo(draft: &mut EditorSession, inverse: Inverse) -> Result<(), EditorHostResponse> {
    let restored = match inverse {
        Inverse::Route(request) => {
            let response = dispatch_edit(draft, request);
            return if response.is_success() { Ok(()) } else { Err(response) };
        }
        Inverse::Created(node) => {
            let deleted = draft.delete_nodes(&[node.as_str()]);
            return match deleted.status {
                EditorCommandStatus::Succeeded => Ok(()),
                EditorCommandStatus::NoOp => Err(not_applied(format!(
                    "the world cannot lose node '{node}', so no undo takes it back"
                ))),
                EditorCommandStatus::Failed => Err(command_response(deleted, None)),
            };
        }
        Inverse::Nodes(snapshot) => draft.edit_context().state().restore_node_snapshot(&snapshot),
        Inverse::Component {
            snapshot,
            node,
            component,
        } => draft
            .edit_context()
            .state()
            .restore_removed_component(&snapshot, &node, &component),
    };
    restored.map_err(|error| not_applied(format!("the world before it cannot be put back ({error})")))
}
