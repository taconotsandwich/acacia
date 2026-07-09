use super::{route_arg, route_descriptor};
use crate::host::EditorHostValue;

pub(super) fn descriptor(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {

        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" => route_descriptor(
            route,
            "query",
            "Read editor console entries.",
            vec![route_arg(
                "filter",
                "object { minimumLevel?: string, search?: string, category?: string, includeCollapsed?: bool }",
                false,
                "Console entry filter.",
            )],
            "list<ConsoleLogEntry>",
            Vec::new(),
        ),

        "Acacia.Editor.Diagnostics.EditorConsole.Clear" => route_descriptor(
            route,
            "command",
            "Clear editor console entries.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled" => route_descriptor(
            route,
            "command",
            "Set whether PlayMode pauses when the runtime logs an error.",
            vec![route_arg("enabled", "bool", true, "Error-pause enabled state.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled" => route_descriptor(
            route,
            "command",
            "Set whether console duplicate collapse is enabled.",
            vec![route_arg("enabled", "bool", true, "Collapse enabled state.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay" => route_descriptor(
            route,
            "command",
            "Set whether the console clears when entering play mode.",
            vec![route_arg("enabled", "bool", true, "Clear-on-play state.")],
            "command result",
            Vec::new(),
        ),

        "Acacia.Editor.Diagnostics.EditorConsole.Execute" => route_descriptor(
            route,
            "command+value",
            "Execute an editor console command line.",
            vec![route_arg(
                "commandLine",
                "string",
                true,
                "Console command line.",
            )],
            "object ConsoleCommandResult",
            Vec::new(),
        ),

        "Acacia.Editor.Diagnostics.EditorConsole.GetCommands" => route_descriptor(
            route,
            "query",
            "List available editor console commands.",
            Vec::new(),
            "list<ConsoleCommand>",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}
