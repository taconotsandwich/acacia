use super::schema::{property_schema_value, property_value_for_field};
use crate::{
    host::{bool_arg, command_response, object, optional_string_arg, string_arg},
    session::EditorSession,
    state::{EditorPanelSnapshot, Node},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(super) fn script_name_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    optional_string_arg(request, "script").ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires string argument 'script'.", request.api),
        )
    })
}

impl EditorSession {
    pub(super) fn inspector_attachable_scripts_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.snapshot();
        if !snapshot.nodes.iter().any(|node| node.id == entity) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        }
        let scripts = self
            .attachable_scripts(&entity)
            .into_iter()
            .map(EditorHostValue::String)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(scripts)))
    }

    pub(super) fn inspector_attach_script_route(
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
        command_response(self.attach_script_to_node(&entity, &script), None)
    }

    pub(super) fn inspector_detach_script_route(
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
        command_response(self.detach_script_from_node(&entity, &script), None)
    }

    pub(super) fn inspector_set_script_enabled_route(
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
            self.set_script_enabled_on_node(&entity, &script, enabled),
            None,
        )
    }
}

/// The C# scripts attached to all of `targets` (intersection by script key),
/// each as `{ scriptType, fields }`. Scripts serialize separately from native
/// components, so the inspector context exposes them under their own key.
pub(super) fn node_scripts_value(
    snapshot: &EditorPanelSnapshot,
    targets: &[String],
) -> EditorHostValue {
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
        .map(|(name, fields)| script_state_value(snapshot, name, fields, &first.refs))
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
    fields: &acacia_binary::Value,
    refs: &acacia_node::SerializedReferenceTable,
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
                        Some(refs),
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
fn toml_to_host_value(value: &acacia_binary::Value) -> EditorHostValue {
    match value {
        acacia_binary::Value::String(value) => EditorHostValue::String(value.clone()),
        acacia_binary::Value::Integer(value) => EditorHostValue::I64(*value),
        acacia_binary::Value::Float(value) => EditorHostValue::F64(*value),
        acacia_binary::Value::Boolean(value) => EditorHostValue::Bool(*value),
        acacia_binary::Value::Datetime(value) => EditorHostValue::String(value.to_string()),
        acacia_binary::Value::Array(items) => {
            EditorHostValue::List(items.iter().map(toml_to_host_value).collect())
        }
        acacia_binary::Value::Table(table) => EditorHostValue::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_host_value(value)))
                .collect(),
        ),
    }
}
