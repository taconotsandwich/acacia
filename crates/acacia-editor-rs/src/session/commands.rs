use acacia_script_host::editor::EditorDeclarationKind;
use serde_json::{Value, json};

use super::{EditorPluginSession, invoke_callback, invoke_raw_callback};
use crate::{EditorSessionError, plugins::PluginScope};

impl EditorPluginSession {
    pub(super) fn has_command(&self, id: &str) -> bool {
        has_command(self.context.plugins(), id)
    }

    pub(super) fn disabled_commands(&self) -> Value {
        let mut validators: Vec<_> = self
            .context
            .plugins()
            .callbacks()
            .filter(|callback| callback.kind == "validator")
            .collect();
        validators.sort_by_key(|callback| (callback.type_name, callback.method));
        let mut disabled = Vec::new();
        let mut failures = Vec::new();
        for validator in validators {
            if disabled.contains(&validator.method) {
                continue;
            }
            match invoke_raw_callback(validator.invoke, "") {
                Ok(value) if value == "true" => {}
                Ok(value) if value == "false" => disabled.push(validator.method),
                result => {
                    let error = result
                        .err()
                        .map_or_else(|| "Expected a boolean validator result".to_owned(), |e| e.to_string());
                    failures.push(format!(
                        "Rust editor menu validator for '{}' failed: {error}",
                        validator.method
                    ));
                    disabled.push(validator.method);
                }
            }
        }
        json!({"disabled": disabled, "failures": failures})
    }
}

fn has_command(plugins: &PluginScope, id: &str) -> bool {
    plugins
        .declarations()
        .any(|entry| matches!(entry.kind, EditorDeclarationKind::Command(command) if command.id == id))
        && plugins
            .callbacks()
            .filter(|callback| callback.kind == "command" && callback.type_name.is_empty() && callback.method == id)
            .count()
            == 1
}

pub(super) fn execute(plugins: &PluginScope, context: &Value) -> Result<Value, EditorSessionError> {
    let id = context
        .as_str()
        .or_else(|| context["commandId"].as_str())
        .ok_or(EditorSessionError::MissingArgument { name: "command id" })?;
    if !has_command(plugins, id) {
        return Err(EditorSessionError::MissingHandler {
            kind: "command",
            id: id.to_owned(),
        });
    }
    let arguments = if context.is_string() {
        json!({"commandId": id, "arguments": {}})
    } else {
        context.clone()
    };
    invoke_callback(plugins, "command", "", id, &arguments.to_string()).map_err(|error| {
        EditorSessionError::CommandCallback {
            id: id.to_owned(),
            detail: error.to_string(),
        }
    })?;
    Ok(Value::Null)
}

pub(crate) fn dispatch(
    plugins: &PluginScope,
    route: &str,
    arguments: &Value,
) -> Option<Result<Value, crate::EditorContextError>> {
    match route.strip_prefix("Acacia.Editor.Window.Commands.")? {
        "Execute" => Some(
            execute(
                plugins,
                arguments
                    .get("context")
                    .filter(|context| context.is_object())
                    .unwrap_or(&arguments["commandId"]),
            )
            .map_err(|error| match error {
                EditorSessionError::MissingArgument { .. } => crate::EditorContextError::MissingCommandId,
                EditorSessionError::MissingHandler { id, .. } => crate::EditorContextError::CommandNotExecutable { id },
                EditorSessionError::CommandCallback { id, detail } => {
                    crate::EditorContextError::CommandCallback { id, detail }
                }
                other => crate::EditorContextError::HostRejected {
                    kind: acacia_editor_protocol::EditorHostErrorKind::HostFailure,
                    message: other.to_string(),
                },
            }),
        ),
        method @ ("GetRegisteredCommands" | "Search" | "GetRegisteredMenuItems" | "GetRegisteredShortcuts") => {
            Some(query(plugins, method, arguments))
        }
        _ => None,
    }
}

fn query(plugins: &PluginScope, method: &str, arguments: &Value) -> Result<Value, crate::EditorContextError> {
    let mut document =
        acacia_script_host::editor::document::declarations_from(&plugins.declaration_values(), plugins.level());
    let encoded = match method {
        "GetRegisteredMenuItems" => {
            document
                .menu_items
                .sort_by(|left, right| (left.order, &left.path).cmp(&(right.order, &right.path)));
            serde_json::to_value(document.menu_items)
        }
        "GetRegisteredShortcuts" => serde_json::to_value(document.shortcuts),
        _ => {
            document.commands.sort_by(|left, right| {
                (&left.category, &left.display_name, &left.id).cmp(&(&right.category, &right.display_name, &right.id))
            });
            if method == "Search" {
                let query = arguments["query"]
                    .as_str()
                    .ok_or(crate::EditorContextError::MissingCommandQuery)?
                    .trim()
                    .to_lowercase();
                document.commands.retain(|command| {
                    [
                        &command.id,
                        &command.display_name,
                        &command.category,
                        &command.description,
                    ]
                    .into_iter()
                    .any(|value| value.to_lowercase().contains(&query))
                });
            }
            serde_json::to_value(document.commands)
        }
    };
    encoded.map_err(crate::EditorContextError::from_encode_response)
}
