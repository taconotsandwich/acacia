use crate::session::EditorSession;
use acacia_editor_protocol::{
    routes::DiagnosticsRoute, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

use crate::{
    host::{
        bool_arg, command_response, console_command_result_value, console_command_value,
        console_entry_value, console_level_rank, object_bool_field, object_field,
        object_string_field, string_arg,
    },
    session::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint},
    state::console_entries_with_diagnostics,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: DiagnosticsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        DiagnosticsRoute::DiagnosticsEditorConsoleGetEntries => host.console_entries_route(request),
        DiagnosticsRoute::DiagnosticsEditorConsoleClear => {
            command_response(host.clear_console(), None)
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleSetErrorPauseEnabled => {
            let enabled = match bool_arg(request, "enabled") {
                Ok(value) => value,
                Err(response) => return response,
            };
            host.set_console_error_pause_enabled(enabled);
            command_response(
                EditorCommandResult::succeeded(
                    "Console error-pause state updated.",
                    "console",
                    vec![EditorRefreshHint::Console],
                ),
                None,
            )
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleSetCollapseEnabled => {
            let enabled = match bool_arg(request, "enabled") {
                Ok(value) => value,
                Err(response) => return response,
            };
            host.set_console_collapse_enabled(enabled);
            command_response(
                EditorCommandResult::succeeded(
                    "Console collapse state updated.",
                    "console",
                    vec![EditorRefreshHint::Console],
                ),
                None,
            )
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleSetClearOnPlay => {
            let enabled = match bool_arg(request, "enabled") {
                Ok(value) => value,
                Err(response) => return response,
            };
            host.set_console_clear_on_play(enabled);
            command_response(
                EditorCommandResult::succeeded(
                    "Console clear-on-play state updated.",
                    "console",
                    vec![EditorRefreshHint::Console],
                ),
                None,
            )
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleExecute => {
            host.execute_console_command_route(request)
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleGetCommands => {
            EditorHostResponse::success(Some(EditorHostValue::List(vec![
                console_command_value(
                    "help",
                    "Help",
                    "List available editor console commands.",
                    "help",
                ),
                console_command_value("clear", "Clear", "Clear editor console entries.", "clear"),
            ])))
        }
    }
}

impl EditorSession {
    fn console_entries_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let filter = request.arguments.get("filter").and_then(object_field);
        let minimum_level = filter
            .and_then(|fields| object_string_field(fields, "minimumLevel"))
            .and_then(|value| console_level_rank(&value));
        let search = filter
            .and_then(|fields| object_string_field(fields, "search"))
            .filter(|value| !value.is_empty())
            .map(|value| value.to_lowercase());
        let category = filter
            .and_then(|fields| object_string_field(fields, "category"))
            .filter(|value| !value.is_empty());
        let include_collapsed = filter
            .and_then(|fields| object_bool_field(fields, "includeCollapsed"))
            .unwrap_or(false);
        let snapshot = self.snapshot();
        let mut seen = std::collections::HashSet::<(&'static str, String, String)>::new();
        let entries = console_entries_with_diagnostics(&snapshot)
            .into_iter()
            .filter(|entry| {
                minimum_level.is_none_or(|minimum| {
                    console_level_rank(entry.level.label()).unwrap_or(1) >= minimum
                })
            })
            .filter(|entry| {
                search.as_ref().is_none_or(|search| {
                    entry.message.to_lowercase().contains(search)
                        || entry.source.to_lowercase().contains(search)
                })
            })
            .filter(|entry| {
                category
                    .as_ref()
                    .is_none_or(|category| &entry.source == category)
            })
            .filter(|entry| {
                !self.console_collapse_enabled()
                    || include_collapsed
                    || seen.insert((
                        entry.level.label(),
                        entry.source.clone(),
                        entry.message.clone(),
                    ))
            })
            .map(console_entry_value)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(entries)))
    }

    fn execute_console_command_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let command_line = match string_arg(request, "commandLine") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let command = command_line.trim();
        match command {
            "" => EditorHostResponse::success(Some(console_command_result_value(
                false,
                "No console command was provided.",
            ))),
            "clear" => {
                let result = self.clear_console();
                if result.status == EditorCommandStatus::Failed {
                    command_response(result, None)
                } else {
                    EditorHostResponse::success(Some(console_command_result_value(
                        true,
                        "Console cleared.",
                    )))
                }
            }
            "help" => EditorHostResponse::success(Some(console_command_result_value(
                true,
                "Available commands: help, clear.",
            ))),
            _ => EditorHostResponse::success(Some(console_command_result_value(
                false,
                format!("Unknown console command '{command}'."),
            ))),
        }
    }
}
