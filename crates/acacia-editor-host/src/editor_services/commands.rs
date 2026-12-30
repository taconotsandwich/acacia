use std::collections::BTreeMap;

use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{ManagedEditorRoute, api},
};

use super::EditorServices;
use crate::managed_editor::{ExtensionLookupError, ExtensionProvider};

impl EditorServices {
    /// Serve the five editor `Commands.*` routes across every
    /// loaded extension provider (C#, linked package editors, and native
    /// plugins), including when no C# editor code is loaded.
    pub(crate) fn dispatch_commands_route(
        &self,
        route: ManagedEditorRoute,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        match route {
            ManagedEditorRoute::CommandsGetRegisteredCommands => self.registered_commands_response(),
            ManagedEditorRoute::CommandsSearch => self.search_commands_response(request),
            ManagedEditorRoute::CommandsGetRegisteredMenuItems => self.registered_menu_items_response(),
            ManagedEditorRoute::CommandsGetRegisteredShortcuts => self.registered_shortcuts_response(),
            ManagedEditorRoute::CommandsExecute => self.execute_command_route(request),
            _ => self.dispatch_managed_route(request),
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
        if !self.extension_command_enabled(&command_id) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Editor command '{command_id}' is currently disabled."),
            );
        }

        let depth = self.session.borrow().operation_scope_depth();
        let response = match provider {
            ExtensionProvider::CoreClr => self.dispatch_coreclr_command(&command_id, &arguments),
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
        };
        self.session
            .borrow_mut()
            .close_operation_scopes(depth, "the editor extension code returned");
        self.editor_events.invalidate_menu_state();
        self.window_refresh_due.set(true);
        response
    }

    fn dispatch_coreclr_command(&self, command_id: &str, arguments: &BTreeMap<String, String>) -> EditorHostResponse {
        if !self.uses_managed_extensions() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "C# editor code serves '{}', and none is loaded",
                    api::EDITOR_WINDOW_COMMANDS_EXECUTE
                ),
            );
        }
        let encoded_args = arguments
            .iter()
            .map(|(name, value)| (name.clone(), EditorHostValue::String(value.clone())))
            .collect();
        let context = BTreeMap::from([
            ("commandId".to_owned(), EditorHostValue::String(command_id.to_owned())),
            ("arguments".to_owned(), EditorHostValue::Object(encoded_args)),
        ]);
        let request = EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
            .with_argument("context", EditorHostValue::Object(context));
        acacia_editor_protocol::encode_request(&request)
            .map_err(|error| error.to_string())
            .and_then(|encoded| {
                crate::managed_editor::invoke_startup_json("DispatchStartupRoute", &encoded)
                    .map_err(|error| error.to_string())
            })
            .unwrap_or_else(|error| EditorHostResponse::error(EditorHostErrorKind::HostFailure, error))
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
