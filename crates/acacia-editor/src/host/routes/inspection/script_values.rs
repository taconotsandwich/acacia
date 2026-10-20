//! GetValue and SetValue on a script, named by its descriptor key. They read
//! and write the script's top-level fields as its default rows do, so an
//! edit a `FieldDrawer` makes runs the script's component editor and records
//! its own undo step.

use acacia_api_desc::FieldDescriptor;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

use super::schema::{
    component_descriptor, is_structured_property_value, property_value_for_field,
    property_value_to_edit_string, property_value_to_reference_type,
};
use crate::host::command_response;
use crate::session::{EditorSession, ScriptFieldWrite};
use crate::state::{EditorPanelSnapshot, Node};

/// The script `component` names: a script's descriptor key that names no
/// component of the descriptor manifest. A managed component's key has the
/// same form and keeps the component routes.
pub(super) fn script_of<'a>(snapshot: &'a EditorPanelSnapshot, component: &str) -> Option<&'a str> {
    if component_descriptor(&snapshot.component_descriptors, component).is_some() {
        return None;
    }
    snapshot
        .script_behaviors
        .iter()
        .find(|behavior| behavior.descriptor.key.as_str() == component)
        .map(|behavior| behavior.full_name.as_str())
}

/// The value of field `path` of script `script` on node `entity`.
pub(super) fn script_value(
    snapshot: &EditorPanelSnapshot,
    entity: &str,
    script: &str,
    path: &str,
) -> EditorHostResponse {
    let (node, field) = match script_field(snapshot, entity, script, path) {
        Ok(found) => found,
        Err(response) => return response,
    };
    let stored = node
        .scripts
        .get(script)
        .and_then(acacia_binary::Value::as_table)
        .and_then(|table| table.get(&field.name));
    EditorHostResponse::success(Some(property_value_for_field(
        &field.ty,
        stored,
        field.default_value.as_ref(),
        Some(&node.refs),
    )))
}

impl EditorSession {
    /// Set field `path` of script `script` on node `entity` to `value`.
    /// Like the other value routes it leaves the selection alone.
    pub(super) fn set_script_value(
        &mut self,
        snapshot: &EditorPanelSnapshot,
        entity: &str,
        script: &str,
        path: &str,
        value: &EditorHostValue,
    ) -> EditorHostResponse {
        let reference = match script_field(snapshot, entity, script, path) {
            Ok((_, field)) => field.ty.contains_reference(),
            Err(response) => return response,
        };
        let invalid = |message: String| {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
        };
        let text;
        let write = if reference {
            match property_value_to_reference_type(value) {
                Ok(type_id) => ScriptFieldWrite::ReferenceType(type_id),
                Err(message) => return invalid(message),
            }
        } else if is_structured_property_value(value) {
            return invalid(format!(
                "Script field '{path}' takes a single value; edit its items through ArrayEdit."
            ));
        } else {
            text = match property_value_to_edit_string(value) {
                Ok(text) => text,
                Err(message) => return invalid(message),
            };
            ScriptFieldWrite::Value(&text)
        };
        command_response(
            self.write_node_script_field(entity, script, path, write),
            None,
        )
    }
}

/// Node `entity`, which must carry script `script`, and the script's
/// editor-visible top-level field `path`.
fn script_field<'a>(
    snapshot: &'a EditorPanelSnapshot,
    entity: &str,
    script: &str,
    path: &str,
) -> Result<(&'a Node, &'a FieldDescriptor), EditorHostResponse> {
    let state = |message: String| EditorHostResponse::error(EditorHostErrorKind::State, message);
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == entity)
        .ok_or_else(|| state(format!("Node '{entity}' was not found.")))?;
    if !node.scripts.contains_key(script) {
        return Err(state(format!(
            "Script '{script}' is not attached to node '{entity}'."
        )));
    }
    let behavior = snapshot
        .script_behaviors
        .iter()
        .find(|behavior| behavior.full_name == script)
        .ok_or_else(|| {
            state(format!(
                "Script '{script}' is not in the behaviour manifest."
            ))
        })?;
    let field = behavior
        .editor_visible_fields()
        .find(|field| field.name == path)
        .ok_or_else(|| {
            state(format!(
                "Script '{script}' has no top-level field '{path}'."
            ))
        })?;
    Ok((node, field))
}
