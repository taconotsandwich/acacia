use crate::{
    host::{
        bool_arg, command_response, console_command_value, EditorHost, EditorHostRequest,
        EditorHostResponse, EditorHostValue,
    },
    service::{EditorCommandResult, EditorRefreshHint},
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" => {
            Some(host.console_entries_route(request))
        }
        "Acacia.Editor.Diagnostics.EditorConsole.Clear" => {
            Some(command_response(host.service.clear_console(), None))
        }
        "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled" => {
            host.console_error_pause_enabled = match bool_arg(request, "enabled") {
                Ok(value) => value,
                Err(response) => return Some(response),
            };
            Some(command_response(
                EditorCommandResult::succeeded(
                    "Console error-pause state updated.",
                    "console",
                    vec![EditorRefreshHint::Console],
                ),
                None,
            ))
        }
        "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled" => {
            host.console_collapse_enabled = match bool_arg(request, "enabled") {
                Ok(value) => value,
                Err(response) => return Some(response),
            };
            Some(command_response(
                EditorCommandResult::succeeded(
                    "Console collapse state updated.",
                    "console",
                    vec![EditorRefreshHint::Console],
                ),
                None,
            ))
        }
        "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay" => {
            host.console_clear_on_play = match bool_arg(request, "enabled") {
                Ok(value) => value,
                Err(response) => return Some(response),
            };
            Some(command_response(
                EditorCommandResult::succeeded(
                    "Console clear-on-play state updated.",
                    "console",
                    vec![EditorRefreshHint::Console],
                ),
                None,
            ))
        }
        "Acacia.Editor.Diagnostics.EditorConsole.Execute" => {
            Some(host.execute_console_command_route(request))
        }
        "Acacia.Editor.Diagnostics.EditorConsole.GetCommands" => Some(EditorHostResponse::success(
            Some(EditorHostValue::List(vec![
                console_command_value(
                    "help",
                    "Help",
                    "List available editor console commands.",
                    "help",
                ),
                console_command_value("clear", "Clear", "Clear editor console entries.", "clear"),
            ])),
        )),
        _ => None,
    }
}
