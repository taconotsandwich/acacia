route_group! {
    pub enum ApplicationRoute in Application;
    pub static ROUTES;
    EDITOR_SESSION_APPLICATION_SUMMARY => EditorApplicationSession {
        api: "Acacia.Editor.Session.Application.Summary",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Return the current editor session/project summary.",
        arguments: [
        ],
        result: "object { projectPath, projectName, engineVersion, isDirty, playModeState }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => EditorApplicationPlayModeState {
        api: "Acacia.Editor.Session.Application.PlayModeState",
        kind: Query,
        scope: Session,
        agent: true,
        description: "Return the current play mode state.",
        arguments: [
        ],
        result: "string: Edit | Playing | Paused",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE => EditorApplicationEnterPlayMode {
        api: "Acacia.Editor.Session.Application.EnterPlayMode",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Enter play mode for the editor session.",
        arguments: [
            ("plan", "string", false, "The plan to start instead of the chosen one, which stays chosen."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::PlayState, crate::routes::RefreshTarget::World],
        notes: [
            "Starts each game of the plan in the world it names, or else in the current world document.",
            "A game that refers to what another one publishes starts once it is published.",
            "A build that a game cannot start without is made first, as a job; Play starts after it.",
        ],
    }
    EDITOR_SESSION_APPLICATION_PAUSE_PLAY_MODE => EditorApplicationPausePlayMode {
        api: "Acacia.Editor.Session.Application.PausePlayMode",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Pause play mode.",
        arguments: [
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession],
        refresh: [crate::routes::RefreshTarget::PlayState, crate::routes::RefreshTarget::World],
        notes: [],
    }
    EDITOR_SESSION_APPLICATION_STEP_FRAME => EditorApplicationStepFrame {
        api: "Acacia.Editor.Session.Application.StepFrame",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Advance play mode by one or more deterministic frames.",
        arguments: [
            ("frames", "u64", false, "Number of fixed-step frames to advance (default 1)."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession],
        refresh: [crate::routes::RefreshTarget::PlayState, crate::routes::RefreshTarget::World],
        notes: ["Ticks the active runtime world."],
    }
    EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE => EditorApplicationExitPlayMode {
        api: "Acacia.Editor.Session.Application.ExitPlayMode",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Exit play mode and return to edit state.",
        arguments: [
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend],
        refresh: [crate::routes::RefreshTarget::PlayState, crate::routes::RefreshTarget::World],
        notes: ["Exiting while already stopped is a successful no-op."],
    }
    EDITOR_SESSION_APPLICATION_PLAY_STATE_SNAPSHOT => EditorApplicationPlayStateSnapshot {
        api: "Acacia.Editor.Session.Application.PlayStateSnapshot",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Serialize the live play-mode world back to a node-file tree so an agent can read component values the simulation produced. Requires a runtime backend and an active play session.",
        arguments: [
        ],
        result: "object: serialized NodeFile { node_file, node: [..] }",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession],
        refresh: [],
        notes: ["Errors when no runtime backend is installed or no play session is active."],
    }
    EDITOR_SESSION_APPLICATION_SEND_COMMAND => EditorApplicationSendCommand {
        api: "Acacia.Editor.Session.Application.SendCommand",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Inject a string command into a live play session by writing a running script's public string field. The headless 'input' channel for command-driven games (e.g. feeding a chess move): the script reads the value on the next StepFrame. Requires a runtime backend and an active scripted play session.",
        arguments: [
            ("script", "string", true, "Script class name as it appears in the node scripts table (e.g. \"ChessGame\")."),
            ("field", "string", false, "Public string field on the script to write (default \"Command\")."),
            ("value", "string", true, "The command value delivered to the script (e.g. a UCI move \"e2e4\")."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession],
        refresh: [],
        notes: ["Errors when no backend/active session, or the script/field is unknown."],
    }
    EDITOR_SESSION_APPLICATION_SEND_INPUT => EditorApplicationSendInput {
        api: "Acacia.Editor.Session.Application.SendInput",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Drive the live play session's keyboard for the next frame — the headless 'input' channel for real-time, input-driven games. The backend feeds raw device state so a running script reads it through the normal Keyboard API (Keyboard.Current.IsPressed) on the next StepFrame; the agent is the player. State persists until the next call: hold a key by repeating it each step, release it by omitting it. Requires a runtime backend and an active scripted play session.",
        arguments: [
            ("keys", "string | list<string>", false, "One control name or a list of names held this frame, e.g. [\"ArrowLeft\", \"Space\"] (matching the engine's Key enum). Empty or omitted releases all keys."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession],
        refresh: [],
        notes: ["Errors when no backend or no active session accepts input."],
    }
    EDITOR_SESSION_APPLICATION_SEND_POINTER => EditorApplicationSendPointer {
        api: "Acacia.Editor.Session.Application.SendPointer",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Drive the live play session's mouse for the next frame — the pointer counterpart to SendInput. Sets the cursor position and the held buttons so a running script reads them through the mouse control paths (Mouse/Position, Mouse/LeftButton) on the next StepFrame. State persists until the next call. Requires a runtime backend and an active scripted play session.",
        arguments: [
            ("x", "number", true, "Cursor x position (viewport pixels)."),
            ("y", "number", true, "Cursor y position (viewport pixels)."),
            ("buttons", "string | list<string>", false, "One button name or a list held this frame under Mouse/, e.g. [\"LeftButton\"]. Empty or omitted releases all buttons."),
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActivePlaySession],
        refresh: [],
        notes: ["Errors when no backend or no active session accepts input."],
    }
    EDITOR_SESSION_APPLICATION_RENDER_FRAME => EditorApplicationRenderFrame {
        api: "Acacia.Editor.Session.Application.RenderFrame",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Render the current world document to an image file offscreen (a headless screenshot) so an agent can see what it is building without a window. In Play, a session that draws its own frames answers with the frame the Game View shows, at the Game View's size. Requires a runtime backend with a GPU adapter; the active camera drives the view and clear color.",
        arguments: [
            ("path", "string", true, "Output image file to write (PNG, by extension)."),
            ("width", "u64", false, "Image width in pixels (default 640, or the Game View's width in Play)."),
            ("height", "u64", false, "Image height in pixels (default 360, or the Game View's height in Play)."),
        ],
        result: "object: { path, width, height, nonBlank, meanLuma }",
        requirements: [crate::routes::RouteRequirement::RuntimeBackend, crate::routes::RouteRequirement::ActiveWorld],
        refresh: [],
        notes: ["Errors when no runtime backend is installed or no GPU adapter is available."],
    }
    EDITOR_SESSION_APPLICATION_SAVE_CURRENT_WORLD => EditorApplicationSaveCurrentWorld {
        api: "Acacia.Editor.Session.Application.SaveCurrentWorld",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Save the current world document.",
        arguments: [
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World],
        notes: [],
    }
    EDITOR_SESSION_APPLICATION_SAVE_ALL => EditorApplicationSaveAll {
        api: "Acacia.Editor.Session.Application.SaveAll",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Save the current world document.",
        arguments: [
        ],
        result: "command result",
        requirements: [crate::routes::RouteRequirement::ActiveWorld],
        refresh: [crate::routes::RefreshTarget::World],
        notes: [],
    }
    EDITOR_WINDOW_APPLICATION_REPAINT_ALL => EditorApplicationRepaintAll {
        api: "Acacia.Editor.Window.Application.RepaintAll",
        kind: Command,
        scope: Window,
        agent: true,
        description: "Record a repaint request.",
        arguments: [
        ],
        result: "no-op command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::Viewport],
        notes: [],
    }
    EDITOR_SESSION_PLAY_SESSION => EditorApplicationPlayInspectionSession {
        api: "Acacia.Editor.Session.Play.Session",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Name the running Play session, which every inspection request carries.",
        arguments: [
            (
                "instance",
                "string",
                false,
                "The name of a running game, from playInstances of the session's snapshot; absent means the one with \
                 the focus."
            ),
        ],
        result: "object: { session: string|null }",
        requirements: [],
        refresh: [],
        notes: [],
    }
    EDITOR_SESSION_PLAY_PLANS => EditorApplicationPlayPlans {
        api: "Acacia.Editor.Session.Play.Plans",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "List the plans play mode can start, with the numbers of those that take some.",
        arguments: [],
        result: "list<object { name: string, source: \"editor\" | \"project\" | \"package\", package: string | null, \
            chosen: bool, counts: object { servers, clients, bots } of object { value, default, limit } | null }>",
        requirements: [],
        refresh: [],
        notes: ["The session reads the project's plans from its manifest, so a published snapshot cannot answer."],
    }
    EDITOR_SESSION_PLAY_CHOOSE_PLAN => EditorApplicationChoosePlayPlan {
        api: "Acacia.Editor.Session.Play.ChoosePlan",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Choose the plan play mode starts for this project.",
        arguments: [
            ("plan", "string", true, "The name of the plan, from Play.Plans."),
            ("servers", "integer", false, "How many servers a preset starts; absent keeps its number."),
            ("clients", "integer", false, "How many clients a preset starts; absent keeps its number."),
            ("bots", "integer", false, "How many bots a preset starts; absent keeps its number."),
        ],
        result: "command result",
        requirements: [],
        refresh: [crate::routes::RefreshTarget::PlayState],
        notes: ["The editor keeps the choice for the user and the project, outside the project manifest."],
    }
    EDITOR_SESSION_PLAY_FOCUS => EditorApplicationFocusPlayGame {
        api: "Acacia.Editor.Session.Play.Focus",
        kind: Command,
        scope: Session,
        agent: true,
        description: "Show a running game of play mode in the Game View and the panels.",
        arguments: [
            ("name", "string", true, "The name of the game, from playInstances of the session's snapshot."),
        ],
        result: "command result",
        requirements: [
            crate::routes::RouteRequirement::RuntimeBackend,
            crate::routes::RouteRequirement::ActivePlaySession,
        ],
        refresh: [crate::routes::RefreshTarget::PlayState, crate::routes::RefreshTarget::World],
        notes: [
            "The nodes selected in the game before stay selected where this game holds them too.",
            "Every route that speaks to the running game speaks to this one from then on.",
        ],
    }
    EDITOR_SESSION_PLAY_INSPECT => EditorApplicationPlayInspect {
        api: "Acacia.Editor.Session.Play.Inspect",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Ask a domain of the running Play session what it sees.",
        arguments: [
            ("session", "string", true, "The session the request is meant for; any other refuses it."),
            ("domain", "string", true, "The domain to ask."),
            ("query", "string", false, "The domain's own query, base64-encoded."),
            (
                "instance",
                "string",
                false,
                "The name of a running game, from playInstances of the session's snapshot; absent means the one with \
                 the focus."
            ),
        ],
        result: "object: { status: \"ok\", session, domain, frame, records: [{ entity, graph, revision, execution, sourceNode, payload }] }, or { status: \"unavailable\", reason, detail }",
        requirements: [],
        refresh: [],
        notes: ["The running session answers, so a published snapshot cannot; this route never changes the game."],
    }
    EDITOR_SESSION_PLAY_COMMAND => EditorApplicationPlayInspectionCommand {
        api: "Acacia.Editor.Session.Play.Command",
        kind: CommandValue,
        scope: Session,
        agent: true,
        description: "Hand a domain of the running Play session a command, and read back what it changed.",
        arguments: [
            ("session", "string", true, "The session the command is meant for; any other refuses it."),
            ("domain", "string", true, "The domain to command."),
            ("command", "string", true, "The domain's own command, base64-encoded."),
            (
                "instance",
                "string",
                false,
                "The name of a running game, from playInstances of the session's snapshot; absent means the one with \
                 the focus."
            ),
        ],
        result: "object: { status: \"ok\", session, domain, frame, records: [{ entity, graph, revision, execution, sourceNode, payload }] }, or { status: \"unavailable\", reason, detail }",
        requirements: [],
        refresh: [],
        notes: [],
    }
}
