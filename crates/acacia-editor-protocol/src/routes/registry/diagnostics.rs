route_group! {
    pub enum DiagnosticsRoute;
    pub static ROUTES;
    DIAGNOSTICS_EDITOR_CONSOLE_GET_ENTRIES => DiagnosticsEditorConsoleGetEntries {
        api: "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleGetEntries)),
        description: "Read editor console entries.",
        arguments: [
            ("filter", "object { minimumLevel?: string, search?: string, category?: string, includeCollapsed?: bool }", false, "Console entry filter."),
            ("since", "u64", false, "Return only logged entries numbered after this sequence number."),
        ],
        result: "list<ConsoleLogEntry>",
        requirements: [],
        refresh: [],
        notes: ["Each logged entry carries its sequence number, which never changes; validation diagnostics carry null and are left out when since is given. Pass the largest sequence number seen as since to read only what was logged after it."],
    }
    DIAGNOSTICS_EDITOR_CONSOLE_CLEAR => DiagnosticsEditorConsoleClear {
        api: "Acacia.Editor.Diagnostics.EditorConsole.Clear",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleClear)),
        description: "Clear editor console entries.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Console],
        notes: [],
    }
    DIAGNOSTICS_EDITOR_CONSOLE_SET_ERROR_PAUSE_ENABLED => DiagnosticsEditorConsoleSetErrorPauseEnabled {
        api: "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleSetErrorPauseEnabled)),
        description: "Set whether PlayMode pauses when the runtime logs an error.",
        arguments: [
            ("enabled", "bool", true, "Error-pause enabled state."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Console],
        notes: [],
    }
    DIAGNOSTICS_EDITOR_CONSOLE_SET_COLLAPSE_ENABLED => DiagnosticsEditorConsoleSetCollapseEnabled {
        api: "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleSetCollapseEnabled)),
        description: "Set whether console duplicate collapse is enabled.",
        arguments: [
            ("enabled", "bool", true, "Collapse enabled state."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Console],
        notes: [],
    }
    DIAGNOSTICS_EDITOR_CONSOLE_SET_CLEAR_ON_PLAY => DiagnosticsEditorConsoleSetClearOnPlay {
        api: "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay",
        kind: Command,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleSetClearOnPlay)),
        description: "Set whether the console clears when entering play mode.",
        arguments: [
            ("enabled", "bool", true, "Clear-on-play state."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Console],
        notes: [],
    }
    DIAGNOSTICS_EDITOR_CONSOLE_EXECUTE => DiagnosticsEditorConsoleExecute {
        api: "Acacia.Editor.Diagnostics.EditorConsole.Execute",
        kind: CommandValue,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleExecute)),
        description: "Execute an editor console command line.",
        arguments: [
            ("commandLine", "string", true, "Console command line."),
        ],
        result: "object ConsoleCommandResult",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Console],
        notes: [],
    }
    DIAGNOSTICS_EDITOR_CONSOLE_GET_COMMANDS => DiagnosticsEditorConsoleGetCommands {
        api: "Acacia.Editor.Diagnostics.EditorConsole.GetCommands",
        kind: Query,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleGetCommands)),
        description: "List available editor console commands.",
        arguments: [
        ],
        result: "list<ConsoleCommand>",
        requirements: [],
        refresh: [],
        notes: [],
    }
}
