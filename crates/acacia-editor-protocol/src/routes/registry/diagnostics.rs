route_group! {
    pub enum DiagnosticsRoute;
    pub static ROUTES;
    EDITOR_SESSION_CONSOLE_GET_ENTRIES => DiagnosticsEditorConsoleGetEntries {
        api: "Acacia.Editor.Session.Console.GetEntries",
        kind: Query,
        scope: Session,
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
    EDITOR_SESSION_CONSOLE_CLEAR => DiagnosticsEditorConsoleClear {
        api: "Acacia.Editor.Session.Console.Clear",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleClear)),
        description: "Clear editor console entries.",
        arguments: [
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Console],
        notes: [],
    }
    EDITOR_SESSION_CONSOLE_SET_ERROR_PAUSE_ENABLED => DiagnosticsEditorConsoleSetErrorPauseEnabled {
        api: "Acacia.Editor.Session.Console.SetErrorPauseEnabled",
        kind: Command,
        scope: Session,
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
    EDITOR_SESSION_CONSOLE_SET_COLLAPSE_ENABLED => DiagnosticsEditorConsoleSetCollapseEnabled {
        api: "Acacia.Editor.Session.Console.SetCollapseEnabled",
        kind: Command,
        scope: Session,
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
    EDITOR_SESSION_CONSOLE_SET_CLEAR_ON_PLAY => DiagnosticsEditorConsoleSetClearOnPlay {
        api: "Acacia.Editor.Session.Console.SetClearOnPlay",
        kind: Command,
        scope: Session,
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
    EDITOR_SESSION_CONSOLE_EXECUTE => DiagnosticsEditorConsoleExecute {
        api: "Acacia.Editor.Session.Console.Execute",
        kind: CommandValue,
        scope: Session,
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
    EDITOR_SESSION_CONSOLE_GET_COMMANDS => DiagnosticsEditorConsoleGetCommands {
        api: "Acacia.Editor.Session.Console.GetCommands",
        kind: Query,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorConsoleGetCommands)),
        description: "List available editor console commands.",
        arguments: [
        ],
        result: "list<ConsoleCommand>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_TARGET => DiagnosticsEditorProfilerTarget {
        api: "Acacia.Editor.Session.Profiler.Target",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerTarget),
        ),
        description: "Read or set the active profiler inspection target.",
        arguments: [
            (
                "value",
                "\"EditorViewport\" | \"PlayMode\" | \"Remote\"",
                false,
                "Target profiler source to select; omitted reads the active target."
            ),
        ],
        result: "\"EditorViewport\" | \"PlayMode\" | \"Remote\"",
        requirements: [],
        refresh: [],
        notes: ["Setting a target pins it against automatic Play switches and clears frame selection."],
    }
    EDITOR_SESSION_PROFILER_CONFIG => DiagnosticsEditorProfilerConfig {
        api: "Acacia.Editor.Session.Profiler.Config",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerConfig),
        ),
        description: "Read or update the active profiler target configuration.",
        arguments: [
            (
                "value",
                "object { enabled?: bool, \
                 detailLevel?: \"Minimal\" | \"Standard\" | \"Detailed\", \
                 gpuProfiling?: bool, ringBufferCapacity?: u64 }",
                false,
                "Profiler configuration fields to update; omitted reads current config."
            ),
        ],
        result: "object { enabled: bool, \
                 detailLevel: \"Minimal\" | \"Standard\" | \"Detailed\", \
                 gpuProfiling: bool, ringBufferCapacity: u64 }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_GET_SNAPSHOT => DiagnosticsEditorProfilerGetSnapshot {
        api: "Acacia.Editor.Session.Profiler.GetSnapshot",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerGetSnapshot),
        ),
        description: "Capture frame summaries and selected frame detail from the active profiler target.",
        arguments: [
            ("frameId", "u64", false, "Frame number to detail; omitted selects the latest frame."),
        ],
        result: "object { target: \"EditorViewport\" | \"PlayMode\" | \"Remote\", \
                 summaries: list<object { frameNumber: u64, totalUs: f64 }>, \
                 selectedFrame: object { frameNumber: u64, totalUs: f64, droppedSpans: u64, \
                 phases: object { earlyUpdateUs: f64, fixedUpdateUs: f64, updateUs: f64, \
                 lateUpdateUs: f64, preRenderUs: f64, renderUs: f64, postRenderUs: f64, \
                 fixedUpdateIterations: u64 }, \
                 systems: list<object { name: string, phase: string, startUs: f64, \
                 durationUs: f64, threadIndex: u64, exclusive: bool }>, \
                 spans: list<object { name: string, startUs: f64, durationUs: f64, depth: u64, threadId: u64 }>, \
                 counters: list<object { name: string, value: i64 }>, \
                 gauges: list<object { name: string, value: f64 }>, \
                 gpuPasses: list<object { name: string, durationUs: f64 }> } | null }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_GET_FRAME => DiagnosticsEditorProfilerGetFrame {
        api: "Acacia.Editor.Session.Profiler.GetFrame",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerGetFrame),
        ),
        description: "Read detailed telemetry for one captured frame on the active profiler target.",
        arguments: [
            ("frameId", "u64", true, "Frame number to read."),
        ],
        result: "object { frameNumber: u64, totalUs: f64, droppedSpans: u64, \
                 phases: object { earlyUpdateUs: f64, fixedUpdateUs: f64, updateUs: f64, \
                 lateUpdateUs: f64, preRenderUs: f64, renderUs: f64, postRenderUs: f64, \
                 fixedUpdateIterations: u64 }, \
                 systems: list<object { name: string, phase: string, startUs: f64, \
                 durationUs: f64, threadIndex: u64, exclusive: bool }>, \
                 spans: list<object { name: string, startUs: f64, durationUs: f64, depth: u64, threadId: u64 }>, \
                 counters: list<object { name: string, value: i64 }>, \
                 gauges: list<object { name: string, value: f64 }>, \
                 gpuPasses: list<object { name: string, durationUs: f64 }> }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_GET_FRAMES => DiagnosticsEditorProfilerGetFrames {
        api: "Acacia.Editor.Session.Profiler.GetFrames",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerGetFrames),
        ),
        description: "Read detailed telemetry for an inclusive frame range on the active profiler target.",
        arguments: [
            ("range", "object { startFrame: u64, endFrame: u64 }", true, "Inclusive frame range."),
        ],
        result: "list<object { frameNumber: u64, totalUs: f64, droppedSpans: u64, \
                 phases: object { earlyUpdateUs: f64, fixedUpdateUs: f64, updateUs: f64, \
                 lateUpdateUs: f64, preRenderUs: f64, renderUs: f64, postRenderUs: f64, \
                 fixedUpdateIterations: u64 }, \
                 systems: list<object { name: string, phase: string, startUs: f64, \
                 durationUs: f64, threadIndex: u64, exclusive: bool }>, \
                 spans: list<object { name: string, startUs: f64, durationUs: f64, depth: u64, threadId: u64 }>, \
                 counters: list<object { name: string, value: i64 }>, \
                 gauges: list<object { name: string, value: f64 }>, \
                 gpuPasses: list<object { name: string, durationUs: f64 }> }>",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_CLEAR => DiagnosticsEditorProfilerClear {
        api: "Acacia.Editor.Session.Profiler.Clear",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerClear),
        ),
        description: "Clear captured frames on the active profiler target.",
        arguments: [],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_PAUSE => DiagnosticsEditorProfilerPause {
        api: "Acacia.Editor.Session.Profiler.Pause",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerPause),
        ),
        description: "Pause profiler sample recording on the active profiler target.",
        arguments: [],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_RESUME => DiagnosticsEditorProfilerResume {
        api: "Acacia.Editor.Session.Profiler.Resume",
        kind: Command,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerResume),
        ),
        description: "Resume profiler sample recording on the active profiler target.",
        arguments: [],
        result: "command result",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PROFILER_EXPORT_CHROME_TRACE => DiagnosticsEditorProfilerExportChromeTrace {
        api: "Acacia.Editor.Session.Profiler.ExportChromeTrace",
        kind: CommandValue,
        scope: Session,
        binding: crate::routes::RouteBinding::Host(
            crate::routes::HostRoute::Diagnostics(DiagnosticsRoute::DiagnosticsEditorProfilerExportChromeTrace),
        ),
        description: "Export captured frames from the active profiler target as Chrome trace JSON.",
        arguments: [
            (
                "range",
                "object { startFrame: u64, endFrame: u64 }",
                false,
                "Optional inclusive frame range; omitted exports all captured frames."
            ),
        ],
        result: "string",
        requirements: [],
        refresh: [],
        notes: [],
    }
}
