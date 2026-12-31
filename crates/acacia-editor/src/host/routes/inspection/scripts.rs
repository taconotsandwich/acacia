use std::collections::HashMap;

use super::schema::{property_schema_value, property_value_for_field};
use crate::{
    host::{
        route_args::{bool_arg, optional_string_arg, string_arg},
        values::{command_response, object},
    },
    session::{EditorSession, InspectorNodeAction},
    state::{EditorPanelSnapshot, Node, map_foldouts, ordered},
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

pub(super) fn script_name_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    optional_string_arg(request, "script").ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires string argument 'script'.", request.api),
        )
    })
}

impl EditorSession {
    /// Delegates to the snapshot answer so the session surface and the
    /// snapshot-handle surface cannot return different script lists.
    pub(super) fn inspector_attachable_scripts_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        super::queries::attachable_scripts(&self.snapshot(), request)
    }

    pub(super) fn inspector_attach_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::AttachScript(&script);
        command_response(self.act_on_node(&entity, action), None)
    }

    pub(super) fn inspector_detach_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::DetachScript(&script);
        command_response(self.act_on_node(&entity, action), None)
    }

    pub(super) fn inspector_set_section_enabled_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let section = match string_arg(request, "section") {
            Ok(section) if section.starts_with("script:") => section,
            Ok(component) => match self.inspector_component_name(&component) {
                Ok(name) => name,
                Err(response) => return response,
            },
            Err(response) => return response,
        };
        let enabled = match bool_arg(request, "enabled") {
            Ok(enabled) => enabled,
            Err(response) => return response,
        };
        let action = InspectorNodeAction::SetSectionEnabled {
            section: &section,
            enabled,
        };
        command_response(self.act_on_node(&entity, action), None)
    }
}

/// The C# scripts attached to all of `targets` (intersection by script
/// descriptor identity when known, or script key otherwise), each as
/// `{ scriptType, manifestKnown, fields, properties }`. Scripts serialize
/// separately from native components, so the inspector context exposes them
/// under their own key.
pub(super) fn node_scripts_value(snapshot: &EditorPanelSnapshot, targets: &[String]) -> EditorHostValue {
    let target_nodes: Vec<&Node> = targets
        .iter()
        .filter_map(|id| snapshot.nodes.iter().find(|node| node.id == *id))
        .map(|node| &**node)
        .collect();
    if target_nodes.is_empty() || target_nodes.len() != targets.len() {
        return EditorHostValue::List(Vec::new());
    }
    let (first, rest) = target_nodes.split_first().expect("non-empty targets checked above");
    let mut seen_descriptor_ids = std::collections::HashSet::new();
    let scripts = first
        .scripts
        .iter()
        .filter_map(|(name, fields)| {
            let behavior = snapshot
                .script_behaviors
                .iter()
                .find(|behavior| behavior.simple_name == *name || behavior.is_named(name));
            if let Some(behavior) = behavior
                && !seen_descriptor_ids.insert(behavior.descriptor.id)
            {
                return None;
            }
            let mut target_entries = Vec::with_capacity(target_nodes.len());
            target_entries.push((*first, fields));
            for node in rest {
                let entry = node_script_value(snapshot, node, name, behavior)?;
                target_entries.push((*node, entry));
            }
            Some(script_state_value(name, behavior, &target_entries))
        })
        .collect();
    EditorHostValue::List(scripts)
}

fn node_script_value<'a>(
    snapshot: &EditorPanelSnapshot,
    node: &'a Node,
    script_name: &str,
    behavior: Option<&crate::state::ScriptBehaviorEntry>,
) -> Option<&'a acacia_binary::Value> {
    if let Some(value) = node.scripts.get(script_name) {
        return Some(value);
    }
    let behavior = behavior?;
    node.scripts.iter().find_map(|(name, value)| {
        snapshot
            .script_behaviors
            .iter()
            .find(|candidate| candidate.simple_name == *name || candidate.is_named(name))
            .filter(|candidate| candidate.descriptor.id == behavior.descriptor.id)
            .map(|_| value)
    })
}

/// One attached script's inspector payload for the Inspect route. Carries the raw
/// serialized table (`fields`) as before, plus the descriptor-driven model so a
/// headless agent reads back exactly what the UI renders: `manifestKnown` plus a
/// `properties` list of `{schema, value, hasMultipleValues}` for each
/// editor-visible manifest field (value from the table, falling back to the
/// descriptor default), mirroring the component-property shape. A script with no
/// manifest entry reports `manifestKnown: false` and an empty `properties` list
/// (the UI shows a notice).
fn script_state_value(
    script_name: &str,
    behavior: Option<&crate::state::ScriptBehaviorEntry>,
    targets: &[(&Node, &acacia_binary::Value)],
) -> EditorHostValue {
    let first_fields = targets[0].1;
    let properties = behavior
        .map(|behavior| {
            let fields = ordered(behavior.editor_visible_fields());
            let mut foldouts = HashMap::new();
            map_foldouts(&mut foldouts, "", &[], &fields);
            fields
                .into_iter()
                .map(|field| {
                    let values = targets
                        .iter()
                        .map(|(node, fields)| {
                            property_value_for_field(
                                &field.ty,
                                fields.as_table().and_then(|table| table.get(&field.name)),
                                field.default_value.as_ref(),
                                Some(&node.refs),
                            )
                        })
                        .collect::<Vec<_>>();
                    let first = values.first().cloned().unwrap_or_else(|| {
                        property_value_for_field(&field.ty, None, field.default_value.as_ref(), None)
                    });
                    let has_multiple_values = values.iter().any(|value| value != &first);
                    object([
                        (
                            "schema",
                            property_schema_value(field, foldouts.get(&field.name).map(Vec::as_slice), false),
                        ),
                        ("value", first),
                        ("hasMultipleValues", has_multiple_values.into()),
                    ])
                })
                .collect()
        })
        .unwrap_or_default();
    object([
        ("scriptType", EditorHostValue::String(script_name.to_string())),
        ("manifestKnown", EditorHostValue::Bool(behavior.is_some())),
        ("fields", toml_to_host_value(first_fields)),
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
        acacia_binary::Value::Array(items) => EditorHostValue::List(items.iter().map(toml_to_host_value).collect()),
        acacia_binary::Value::Table(table) => EditorHostValue::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_host_value(value)))
                .collect(),
        ),
    }
}
