pub mod api {
    pub const PROJECT_SCRIPTS_BUILD: &str = "Acacia.Project.Scripts.Build";
    pub const EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS: &str = "Acacia.Editor.Session.Scripting.ReloadScripts";
    pub const PROJECT_BUILD: &str = "Acacia.Project.Build";
    pub const EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS: &str = "Acacia.Editor.Session.Lighting.BakeReflections";
    pub const PROJECT_LIGHTING_BAKE: &str = "Acacia.Project.Lighting.Bake";
    pub const EDITOR_SESSION_VIEWPORT_RENDER_FRAME: &str = "Acacia.Editor.Session.Viewport.RenderFrame";
    pub const EDITOR_SESSION_GAME_VIEW_RENDER_FRAME: &str = "Acacia.Editor.Session.GameView.RenderFrame";
    pub const EDITOR_WINDOW_GAME_VIEW_PLAY: &str = "Acacia.Editor.Window.GameView.Play";
    pub const EDITOR_WINDOW_GAME_VIEW_SEND_TEXT: &str = "Acacia.Editor.Window.GameView.SendText";
    pub const EDITOR_WINDOW_GAME_VIEW_SEND_INPUT: &str = "Acacia.Editor.Window.GameView.SendInput";
    pub const EDITOR_WINDOW_GAME_VIEW_INPUT_STATE: &str = "Acacia.Editor.Window.GameView.InputState";
    pub const EDITOR_WINDOW_DOCK_SELECT_PANEL: &str = "Acacia.Editor.Window.Dock.SelectPanel";
    pub const EDITOR_WINDOW_ASSETS_SELECT: &str = "Acacia.Editor.Window.Assets.Select";
    pub const EDITOR_WINDOW_TIMELINE_SCRUB: &str = "Acacia.Editor.Window.Timeline.Scrub";
    pub const EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE: &str = "Acacia.Editor.Window.UI.SetElementImage";
}

use acacia_scripting_tools::RouteScope;

use crate::routes::{LiveRoute, RefreshTarget, Route, RouteArgument, RouteKind, RouteRequirement, RouteSpec};

pub static ROUTES: &[RouteSpec] = &[
    RouteSpec {
        constant: "PROJECT_SCRIPTS_BUILD",
        api: api::PROJECT_SCRIPTS_BUILD,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
        description: "Build the project's C# scripts.",
        arguments: &[],
        result: concat!(
            "object { message: string, outputDir: string | null, ",
            "scriptAssembly: string | null, behaviors: list<string>, descriptorWarning: string | null }"
        ),
        refresh: &[RefreshTarget::Scripts],
        notes: &[
            "A run waits for the build and ends with its message, the output folder, the script assembly, the full \
             names of the script behaviors and the descriptor warning; cancelling the run stops the build. Code in \
             the editor's process gets the run job to observe at once, as jobId. A failure carries the dotnet \
             diagnostics in the error message. Requires the dotnet toolchain.",
        ],
        route: Route::Live(LiveRoute::BuildScripts),
    },
    RouteSpec {
        constant: "EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS",
        api: api::EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Session,
        agent: true,
        off_thread: false,
        requirements: &[
            RouteRequirement::RuntimeBackend,
            RouteRequirement::ActivePlaySession,
            RouteRequirement::CompiledScripts,
        ],
        description: "Reload managed scripts inside the active play session using the current built assembly.",
        arguments: &[],
        result: "object: { mode, message }",
        refresh: &[RefreshTarget::Scripts],
        notes: &["Errors when no managed play session is active, reload is locked, or reload/reattach fails."],
        route: Route::Live(LiveRoute::ReloadScripts),
    },
    RouteSpec {
        constant: "PROJECT_BUILD",
        api: api::PROJECT_BUILD,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
        description: "Build a runnable player (game) for the open project by running the `acacia build` pipeline \
                      (import assets, pack nodes, generate catalog, compile C# + runtime, link, bundle).",
        arguments: PLAYER_BUILD_ARGUMENTS,
        result: "object BuildReport",
        refresh: &[
            RefreshTarget::Project,
            RefreshTarget::Jobs,
            RefreshTarget::Console,
            RefreshTarget::Scripts,
        ],
        notes: &[
            "Pass either direct player build arguments (every argument but id and options, with a profile \
             string) or a pipeline request (exactly one of id or profile object, plus optional options).",
            "Long-running: invokes the cargo + dotnet toolchains as a subprocess. A run waits for the build, ends with \
             its BuildReport and stops the build when it is cancelled, whatever waitForCompletion says. Code in the \
             editor's process gets the run job to observe at once, as jobId, from a direct build or a pipeline request \
             with waitForCompletion=false; with waitForCompletion=true (default) it is held until the build ends and \
             gets the BuildReport. A build that fails carries the reason in the error message. Requires the cargo and \
             dotnet toolchains.",
        ],
        route: Route::Live(LiveRoute::BuildPlayer),
    },
    RouteSpec {
        constant: "EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS",
        api: api::EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS,
        kind: RouteKind::Job,
        scope: RouteScope::Session,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Bake enabled reflection probes using the canonical capture pipeline.",
        arguments: &[],
        result: "object { message: string }",
        refresh: &[RefreshTarget::Jobs, RefreshTarget::Console],
        notes: &[
            "A run waits for the bake and ends with the message it ended with, with each phase it passes as a \
             job.progress event; cancelling the run cancels the bake. Code in the editor's process gets the run job \
             to observe at once, as jobId.",
        ],
        route: Route::Live(LiveRoute::BakeReflectionProbes),
    },
    RouteSpec {
        constant: "PROJECT_LIGHTING_BAKE",
        api: api::PROJECT_LIGHTING_BAKE,
        kind: RouteKind::Job,
        scope: RouteScope::Project,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::OpenProject],
        description: "Bake the saved world's probe volumes and lightmaps off the editor thread.",
        arguments: &[
            RouteArgument {
                name: "scene",
                ty: "string",
                required: false,
                description: concat!(
                    "The scene's .acacia node file, absolute or relative to the project; ",
                    "omitted bakes the world open in the editor, and fails where no editor is open."
                ),
            },
            RouteArgument {
                name: "profile",
                ty: "string",
                required: false,
                description: concat!(
                    "LightingBakeProfileAsset .acaciadata source, relative to the project; ",
                    "omitted uses engine defaults."
                ),
            },
        ],
        result: "object { message: string, written: list<string>, warnings: list<string> }",
        refresh: &[RefreshTarget::Jobs, RefreshTarget::Console],
        notes: &[
            "A run waits for the bake and ends with its message, the files it wrote and the warnings it raised, with \
             each phase it passes as a job.progress event; cancelling the run cancels the bake. Code in the editor's \
             process gets the run job to observe at once, as jobId.",
        ],
        route: Route::Live(LiveRoute::BakeSceneLighting),
    },
    RouteSpec {
        constant: "EDITOR_SESSION_VIEWPORT_RENDER_FRAME",
        api: api::EDITOR_SESSION_VIEWPORT_RENDER_FRAME,
        kind: RouteKind::Query,
        scope: RouteScope::Session,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::Viewport],
        description: "Capture the authoring viewport as a PNG image.",
        arguments: RENDER_ARGUMENTS,
        result: "object { pngBase64, width, height, nonBlank, meanLuma }",
        refresh: &[],
        notes: &[
            "The live viewport renderer is the sole source of this surface.",
            "A headless session draws it offscreen, opening a GPU device at its first capture, and fails when the machine has none.",
            "width and height must be supplied together.",
        ],
        route: Route::Live(LiveRoute::ViewportRenderFrame),
    },
    RouteSpec {
        constant: "EDITOR_SESSION_GAME_VIEW_RENDER_FRAME",
        api: api::EDITOR_SESSION_GAME_VIEW_RENDER_FRAME,
        kind: RouteKind::Query,
        scope: RouteScope::Session,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::GameView],
        description: "Capture the Game View through its runtime camera stack.",
        arguments: RENDER_ARGUMENTS,
        result: "object { pngBase64, width, height, nonBlank, meanLuma }",
        refresh: &[],
        notes: &[
            "The Game View is authoritative for this surface.",
            "A headless session draws it offscreen, opening a GPU device at its first capture, and fails when the machine has none.",
            "width and height must be supplied together.",
        ],
        route: Route::Live(LiveRoute::GameViewRenderFrame),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_GAME_VIEW_PLAY",
        api: api::EDITOR_WINDOW_GAME_VIEW_PLAY,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::GameView],
        description: "Drive or inspect the visible Game View play lifecycle.",
        arguments: &[RouteArgument {
            name: "action",
            ty: "string: enter | stop | pause | resume | step | state",
            required: false,
            description: "Play lifecycle action; omitted means state.",
        }],
        result: "object visible play state",
        refresh: &[RefreshTarget::GameView, RefreshTarget::PlayState],
        notes: &[
            "This route controls the same runtime instance shown by the shell.",
            "With enter, a build that a game cannot start without is made first, as a job; Play starts after it.",
        ],
        route: Route::Live(LiveRoute::GameViewPlay),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_GAME_VIEW_SEND_TEXT",
        api: api::EDITOR_WINDOW_GAME_VIEW_SEND_TEXT,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::ActivePlaySession],
        description: "Insert text into the visible Game View runtime input stream.",
        arguments: &[RouteArgument {
            name: "text",
            ty: "string",
            required: true,
            description: "Non-empty text to insert.",
        }],
        result: "object { queuedText: string, playing: bool }",
        refresh: &[RefreshTarget::GameView],
        notes: &[],
        route: Route::Live(LiveRoute::GameViewSendText),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_GAME_VIEW_SEND_INPUT",
        api: api::EDITOR_WINDOW_GAME_VIEW_SEND_INPUT,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::ActivePlaySession],
        description: "Set held keys in the visible Game View runtime input stream.",
        arguments: &[RouteArgument {
            name: "keys",
            ty: "string | list<string>",
            required: false,
            description: "Held key names; omitted or empty releases every key.",
        }],
        result: "object { queuedKeys: list<string>, playing: bool }",
        refresh: &[RefreshTarget::GameView],
        notes: &[],
        route: Route::Live(LiveRoute::GameViewSendInput),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_GAME_VIEW_INPUT_STATE",
        api: api::EDITOR_WINDOW_GAME_VIEW_INPUT_STATE,
        kind: RouteKind::Query,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::GameView],
        description: "Inspect the visible Game View runtime input state.",
        arguments: &[],
        result: "object runtime input state",
        refresh: &[],
        notes: &[],
        route: Route::Live(LiveRoute::GameViewInputState),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_DOCK_SELECT_PANEL",
        api: api::EDITOR_WINDOW_DOCK_SELECT_PANEL,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor],
        description: "Select a dock panel in the running editor window.",
        arguments: &[RouteArgument {
            name: "panel",
            ty: "string",
            required: true,
            description: "Non-empty dock panel id.",
        }],
        result: "object { panel: string }",
        refresh: &[RefreshTarget::Dock],
        notes: &[],
        route: Route::Live(LiveRoute::DockSelectPanel),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_ASSETS_SELECT",
        api: api::EDITOR_WINDOW_ASSETS_SELECT,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Select a project asset and repaint selection-driven surfaces.",
        arguments: &[RouteArgument {
            name: "path",
            ty: "string",
            required: true,
            description: "Non-empty registry-relative asset path.",
        }],
        result: "object { selected: string }",
        refresh: &[RefreshTarget::Assets, RefreshTarget::Inspector, RefreshTarget::Timeline],
        notes: &["Equivalent to selecting the asset in the visible asset browser."],
        route: Route::Live(LiveRoute::SelectAsset),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_TIMELINE_SCRUB",
        api: api::EDITOR_WINDOW_TIMELINE_SCRUB,
        kind: RouteKind::CommandValue,
        scope: RouteScope::Window,
        agent: true,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::SelectedTimeline],
        description: "Drive the selected timeline's begin/update/end scrub lifecycle.",
        arguments: &[
            RouteArgument {
                name: "action",
                ty: "string: begin | update | end",
                required: true,
                description: "Scrub lifecycle action.",
            },
            RouteArgument {
                name: "time",
                ty: "f32",
                required: false,
                description: "Finite non-negative time required by begin and update.",
            },
        ],
        result: "object timeline scrub state",
        refresh: &[RefreshTarget::Timeline, RefreshTarget::Viewport],
        notes: &["End rejects a time argument and update requires an active scrub."],
        route: Route::Live(LiveRoute::TimelineScrub),
    },
    RouteSpec {
        constant: "EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE",
        api: api::EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE,
        kind: RouteKind::Command,
        scope: RouteScope::Window,
        agent: false,
        off_thread: false,
        requirements: &[RouteRequirement::VisibleEditor],
        description: "Set or clear an RGBA8 editor image on a mounted editor UI element.",
        arguments: &[
            RouteArgument {
                name: "canvas",
                ty: "u64",
                required: true,
                description: "Mounted canvas entity bits.",
            },
            RouteArgument {
                name: "element",
                ty: "u64",
                required: true,
                description: "Target element entity bits.",
            },
            RouteArgument {
                name: "image",
                ty: "object { width: u32, height: u32, pixelsBase64: string } | null",
                required: false,
                description: "RGBA8 sRGB straight-alpha image pixels, or null to clear.",
            },
        ],
        result: "command result",
        refresh: &[],
        notes: &["Internal window UI presentation write used by EditorElement.SetImage(EditorImage?)."],
        route: Route::Live(LiveRoute::UIEditorElementSetImage),
    },
];

const PLAYER_BUILD_ARGUMENTS: &[RouteArgument] = &[
    RouteArgument {
        name: "profile",
        ty: "string | object",
        required: false,
        description: "Build profile: 'dev' (default) or 'release' for direct builds, \
                      or a BuildProfile object for pipeline builds.",
    },
    RouteArgument {
        name: "target",
        ty: "string",
        required: false,
        description: "Target platform (e.g. linux, windows, web); defaults to the host platform.",
    },
    RouteArgument {
        name: "role",
        ty: "string",
        required: false,
        description: "Player role: 'client' (default) or 'server'.",
    },
    RouteArgument {
        name: "outputPath",
        ty: "string",
        required: false,
        description: "Player bundle destination, relative to the project.",
    },
    RouteArgument {
        name: "startupNodeAsset",
        ty: "string",
        required: false,
        description: "Project-relative startup node override.",
    },
    RouteArgument {
        name: "aot",
        ty: "bool",
        required: false,
        description: "Requested AOT state; must agree with a fixed target runtime.",
    },
    RouteArgument {
        name: "id",
        ty: "string",
        required: false,
        description: "Canonical target-dev or target-release profile id \
                      (with a -server suffix for the server) for pipeline builds.",
    },
    RouteArgument {
        name: "options",
        ty: "object | null",
        required: false,
        description: "Build options for pipeline builds; omitted means defaults.",
    },
    RouteArgument {
        name: "host",
        ty: "string",
        required: false,
        description: "Host profile of the project's [build.host.<name>] tables.",
    },
    RouteArgument {
        name: "managedMode",
        ty: "string",
        required: false,
        description: "Managed scripting runtime: 'coreclr' or 'nativeaot'.",
    },
    RouteArgument {
        name: "sizeReport",
        ty: "bool",
        required: false,
        description: "Report the bundle's size by category and group.",
    },
    RouteArgument {
        name: "sizeReference",
        ty: "integer",
        required: false,
        description: "Size in bytes the size report compares the bundle with; asks for the report too.",
    },
    RouteArgument {
        name: "importCacheRetry",
        ty: "string",
        required: false,
        description: "Whether an import that fails on a cache entry clears it and runs again: 'once' or \
                      'off'.",
    },
];

const RENDER_ARGUMENTS: &[RouteArgument] = &[
    RouteArgument {
        name: "width",
        ty: "u32",
        required: false,
        description: "Capture width in pixels (1..=4096); must be supplied with height.",
    },
    RouteArgument {
        name: "height",
        ty: "u32",
        required: false,
        description: "Capture height in pixels (1..=4096); must be supplied with width.",
    },
];
