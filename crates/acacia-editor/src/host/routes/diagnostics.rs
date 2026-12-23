use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::DiagnosticsRoute};

use crate::{
    host::{
        queries::session as snapshot_queries,
        route_args::{bool_arg, string_arg},
        values::{command_response, console_command_result_value},
    },
    session::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint},
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: DiagnosticsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        DiagnosticsRoute::DiagnosticsEditorConsoleGetEntries => {
            snapshot_queries::console_entries(&host.snapshot(), request)
        }
        DiagnosticsRoute::DiagnosticsEditorConsoleClear => command_response(host.clear_console(), None),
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
        DiagnosticsRoute::DiagnosticsEditorConsoleExecute => host.execute_console_command_route(request),
        DiagnosticsRoute::DiagnosticsEditorConsoleGetCommands => snapshot_queries::console_commands(),
        route @ (DiagnosticsRoute::DiagnosticsEditorProfilerTarget
        | DiagnosticsRoute::DiagnosticsEditorProfilerConfig
        | DiagnosticsRoute::DiagnosticsEditorProfilerGetSnapshot
        | DiagnosticsRoute::DiagnosticsEditorProfilerGetFrame
        | DiagnosticsRoute::DiagnosticsEditorProfilerGetFrames
        | DiagnosticsRoute::DiagnosticsEditorProfilerClear
        | DiagnosticsRoute::DiagnosticsEditorProfilerPause
        | DiagnosticsRoute::DiagnosticsEditorProfilerResume
        | DiagnosticsRoute::DiagnosticsEditorProfilerExportChromeTrace) => {
            super::profiler::dispatch_session(host, route, request)
        }
    }
}

impl EditorSession {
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
                    EditorHostResponse::success(Some(console_command_result_value(true, "Console cleared.")))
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
