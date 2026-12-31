use std::collections::BTreeMap;

use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

use super::EditorServices;
use crate::live_routes::CommandsRoute;
use crate::managed_editor::{ExtensionLookupError, ExtensionProvider};

impl EditorServices {
    /// Serve the five editor `Commands.*` routes across every
    /// loaded extension provider (C#, linked package editors, and native
    /// plugins), including when no C# editor code is loaded.
    pub(crate) fn dispatch_commands_route(
        &self,
        route: CommandsRoute,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        self.sync_managed_declarations_if_stale();
        match route {
            CommandsRoute::GetRegisteredCommands => self.registered_commands_response(),
            CommandsRoute::Search => self.search_commands_response(request),
            CommandsRoute::GetRegisteredMenuItems => self.registered_menu_items_response(),
            CommandsRoute::GetRegisteredShortcuts => self.registered_shortcuts_response(),
            CommandsRoute::Execute => self.execute_command_route(request),
        }
    }

    fn sorted_commands(&self) -> Vec<crate::managed_editor::CommandDeclaration> {
        let mut commands = self.managed_editor.borrow().commands.clone();
        commands.sort_by(|left, right| {
            (left.category.as_str(), left.display_name.as_str(), left.id.as_str()).cmp(&(
                right.category.as_str(),
                right.display_name.as_str(),
                right.id.as_str(),
            ))
        });
        commands
    }

    fn registered_commands_response(&self) -> EditorHostResponse {
        encode_value(&self.sorted_commands())
    }

    fn search_commands_response(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(query) = request.arguments.get("query").and_then(EditorHostValue::as_str) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Missing required string argument 'query'.",
            );
        };
        let normalized = query.trim().to_lowercase();
        let mut commands = self.sorted_commands();
        if !normalized.is_empty() {
            commands.retain(|command| {
                [
                    command.id.as_str(),
                    command.display_name.as_str(),
                    command.category.as_str(),
                    command.description.as_str(),
                ]
                .into_iter()
                .any(|field| field.to_lowercase().contains(&normalized))
            });
        }
        encode_value(&commands)
    }

    fn registered_menu_items_response(&self) -> EditorHostResponse {
        let mut items = self.managed_editor.borrow().menu_items.clone();
        items.sort_by(|left, right| (left.order, left.path.as_str()).cmp(&(right.order, right.path.as_str())));
        encode_value(&items)
    }

    fn registered_shortcuts_response(&self) -> EditorHostResponse {
        let mut shortcuts = self.managed_editor.borrow().shortcuts.clone();
        shortcuts.sort_by(|left, right| {
            (
                left.command_id.as_str(),
                left.context.as_deref(),
                left.shortcut.as_str(),
            )
                .cmp(&(
                    right.command_id.as_str(),
                    right.context.as_deref(),
                    right.shortcut.as_str(),
                ))
        });
        encode_value(&shortcuts)
    }

    fn execute_command_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let (command_id, arguments) = match parse_execute_arguments(&request.arguments) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        };
        let registered = self
            .managed_editor
            .borrow()
            .commands
            .iter()
            .any(|command| command.id == command_id);
        let provider = match self.extension_invocations.borrow().command(&command_id) {
            Ok(provider) if registered => provider,
            Ok(_) | Err(ExtensionLookupError::NotRegistered { .. }) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::MissingRoute,
                    format!("No editor command is registered with id '{command_id}'."),
                );
            }
            Err(error @ ExtensionLookupError::Ambiguous { .. }) => {
                return EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
            }
        };
        if let Err(error) = self.extension_command_availability(&command_id) {
            return EditorHostResponse::error(EditorHostErrorKind::State, error.to_string());
        }
        if !self.extension_command_enabled_now(provider, &command_id) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Editor command '{command_id}' is currently disabled."),
            );
        }

        if provider == ExtensionProvider::CoreClr {
            return self.dispatch_managed_route(request);
        }

        let depth = self.session.borrow().operation_scope_depth();
        let response = match provider {
            ExtensionProvider::Native => match self.run_native_command(&command_id) {
                Ok(()) => EditorHostResponse::success(None),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
            },
            ExtensionProvider::Linked => match self.call_rust_editor_typed(
                provider,
                "command",
                serde_json::json!({
                    "commandId": command_id,
                    "arguments": arguments,
                }),
            ) {
                Ok(_) => EditorHostResponse::success(None),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::HostFailure, error.to_string()),
            },
            ExtensionProvider::CoreClr => unreachable!("handled above"),
        };
        self.session
            .borrow_mut()
            .close_operation_scopes(depth, "the editor extension code returned");
        self.editor_events.invalidate_menu_state();
        self.window_refresh_due.set(true);
        response
    }

    /// Evaluate the owning provider's validators against the present editor
    /// state so consecutive requests see immediate selection/session changes
    /// without waiting for a tick or `deliver_editor_events`.
    fn extension_command_enabled_now(&self, provider: ExtensionProvider, command_id: &str) -> bool {
        match provider {
            ExtensionProvider::CoreClr => match crate::managed_editor::disabled_commands() {
                Ok(disabled) => !disabled.iter().any(|id| id == command_id),
                Err(error) => {
                    self.record_validator_failure(
                        "editor extensions",
                        format!("Editor menu validators could not be read, so their commands are disabled: {error}"),
                    );
                    false
                }
            },
            ExtensionProvider::Linked => {
                let Some(editor) = self.rust_editor(ExtensionProvider::Linked) else {
                    return false;
                };
                match super::rust_extensions::validators(&editor) {
                    Ok((disabled, failures)) => {
                        for failure in failures {
                            self.record_validator_failure("Rust editor extensions", failure);
                        }
                        !disabled.iter().any(|id| id == command_id)
                    }
                    Err(error) => {
                        self.record_validator_failure(
                            "Rust editor extensions",
                            format!(
                                "Editor menu validators could not be read, so their commands are disabled: {error}"
                            ),
                        );
                        false
                    }
                }
            }
            ExtensionProvider::Native => true,
        }
    }

    fn record_validator_failure(&self, source: &str, message: String) {
        let mut session = self.session.borrow_mut();
        session.push_console_entry(acacia_editor::state::ConsoleEntry::error(message, source));
        session.publish_snapshot();
    }
}

fn parse_execute_arguments(
    arguments: &BTreeMap<String, EditorHostValue>,
) -> Result<(String, BTreeMap<String, String>), EditorHostResponse> {
    if let Some(raw_context) = arguments.get("context")
        && !matches!(raw_context, EditorHostValue::Null)
    {
        let EditorHostValue::Object(context) = raw_context else {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "'context' must be an object.",
            ));
        };
        let command_id = match context.get("commandId") {
            Some(EditorHostValue::String(id)) => id.clone(),
            Some(_) => {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'commandId' must be a string.",
                ));
            }
            None => {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'context' needs 'commandId'.",
                ));
            }
        };
        let mut parsed_args = BTreeMap::new();
        if let Some(raw_args) = context.get("arguments")
            && !matches!(raw_args, EditorHostValue::Null)
        {
            let EditorHostValue::Object(map) = raw_args else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'arguments' must be an object of strings.",
                ));
            };
            for (name, value) in map {
                let Some(text) = value.as_str() else {
                    return Err(EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!("'{name}' must be a string."),
                    ));
                };
                parsed_args.insert(name.clone(), text.to_owned());
            }
        }
        return Ok((command_id, parsed_args));
    }

    match arguments.get("commandId") {
        Some(EditorHostValue::String(id)) => Ok((id.clone(), BTreeMap::new())),
        Some(EditorHostValue::Null) | None => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Missing required argument 'commandId' or 'context'.",
        )),
        Some(_) => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "'commandId' must be a string.",
        )),
    }
}

fn encode_value<T: serde::Serialize>(value: &T) -> EditorHostResponse {
    match serde_json::to_value(value) {
        Ok(json) => EditorHostResponse::success(Some(EditorHostValue::from_json(json))),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::HostFailure, error.to_string()),
    }
}
