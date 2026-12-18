pub mod api {
    pub const AUTHORING_LIGHTING_BAKE_REFLECTIONS: &str = "Acacia.Editor.Authoring.Lighting.BakeReflections";
    pub const AUTHORING_LIGHTING_BAKE_SCENE: &str = "Acacia.Editor.Authoring.Lighting.BakeScene";
    pub const DIAGNOSTICS_JOBS_CANCEL: &str = "Acacia.Editor.Diagnostics.Jobs.Cancel";
    pub const BUILD_BUILD_PIPELINE_BUILD: &str = "Acacia.Editor.Build.BuildPipeline.Build";
    pub const BUILD_BUILD_PIPELINE_CLEAN: &str = "Acacia.Editor.Build.BuildPipeline.Clean";
    pub const VIEWPORT_RENDER_FRAME: &str = "Acacia.Editor.Viewport.RenderFrame";
    pub const GAME_VIEW_RENDER_FRAME: &str = "Acacia.Editor.GameView.RenderFrame";
    pub const GAME_VIEW_PLAY: &str = "Acacia.Editor.GameView.Play";
    pub const GAME_VIEW_SEND_TEXT: &str = "Acacia.Editor.GameView.SendText";
    pub const GAME_VIEW_SEND_INPUT: &str = "Acacia.Editor.GameView.SendInput";
    pub const GAME_VIEW_INPUT_STATE: &str = "Acacia.Editor.GameView.InputState";
    pub const DOCK_SELECT_PANEL: &str = "Acacia.Editor.Dock.SelectPanel";
    pub const LIVE_SELECT_ASSET: &str = "Acacia.Editor.Live.SelectAsset";
    pub const LIVE_TIMELINE_SCRUB: &str = "Acacia.Editor.Live.TimelineScrub";
}

use crate::routes::{LiveRoute, RefreshTarget, RouteArgument, RouteBinding, RouteKind, RouteRequirement, RouteSpec};

pub static ROUTES: &[RouteSpec] = &[
    RouteSpec {
        constant: "AUTHORING_LIGHTING_BAKE_REFLECTIONS",
        api: api::AUTHORING_LIGHTING_BAKE_REFLECTIONS,
        kind: RouteKind::CommandValue,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Bake enabled reflection probes using the canonical capture pipeline and report an asynchronous job.",
        arguments: &[],
        result: "u64 EditorJobId",
        refresh: &[RefreshTarget::Jobs, RefreshTarget::Console],
        notes: &[],
        binding: RouteBinding::Live(LiveRoute::BakeReflectionProbes),
    },
    RouteSpec {
        constant: "AUTHORING_LIGHTING_BAKE_SCENE",
        api: api::AUTHORING_LIGHTING_BAKE_SCENE,
        kind: RouteKind::CommandValue,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Bake the saved world's probe volumes and lightmaps off the editor thread.",
        arguments: &[RouteArgument {
            name: "profile",
            ty: "string",
            required: false,
            description: "Project-relative LightingBakeProfileAsset source; omitted uses engine defaults.",
        }],
        result: "u64 EditorJobId",
        refresh: &[RefreshTarget::Jobs, RefreshTarget::Console],
        notes: &[],
        binding: RouteBinding::Live(LiveRoute::BakeSceneLighting),
    },
    RouteSpec {
        constant: "DIAGNOSTICS_JOBS_CANCEL",
        api: api::DIAGNOSTICS_JOBS_CANCEL,
        kind: RouteKind::Command,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Request cancellation from the job's existing background owner.",
        arguments: &[RouteArgument {
            name: "id",
            ty: "u64",
            required: true,
            description: "Editor job id.",
        }],
        result: "command result",
        refresh: &[RefreshTarget::Jobs, RefreshTarget::Console],
        notes: &[],
        binding: RouteBinding::Live(LiveRoute::CancelJob),
    },
    RouteSpec {
        constant: "BUILD_BUILD_PIPELINE_BUILD",
        api: api::BUILD_BUILD_PIPELINE_BUILD,
        kind: RouteKind::CommandValue,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Build a project player and return its final report.",
        arguments: &[
            RouteArgument {
                name: "id",
                ty: "string",
                required: false,
                description: "Canonical target-dev or target-release profile id.",
            },
            RouteArgument {
                name: "profile",
                ty: "object",
                required: false,
                description: "Build profile, supplied instead of id.",
            },
            RouteArgument {
                name: "options",
                ty: "object | null",
                required: false,
                description: "Build options; omitted means defaults.",
            },
        ],
        result: "BuildReport",
        refresh: &[RefreshTarget::Project, RefreshTarget::Jobs, RefreshTarget::Console],
        notes: &["Exactly one of id and profile is required."],
        binding: RouteBinding::Live(LiveRoute::BuildPipelineBuild),
    },
    RouteSpec {
        constant: "BUILD_BUILD_PIPELINE_CLEAN",
        api: api::BUILD_BUILD_PIPELINE_CLEAN,
        kind: RouteKind::Command,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::OpenProject],
        description: "Remove the products and caches of a build profile.",
        arguments: &[RouteArgument {
            name: "id",
            ty: "string",
            required: true,
            description: "Canonical target-dev or target-release profile id, with a -server suffix for the server.",
        }],
        result: "command result",
        refresh: &[RefreshTarget::Project, RefreshTarget::Console],
        notes: &[],
        binding: RouteBinding::Live(LiveRoute::BuildPipelineClean),
    },
    RouteSpec {
        constant: "VIEWPORT_RENDER_FRAME",
        api: api::VIEWPORT_RENDER_FRAME,
        kind: RouteKind::Query,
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
        binding: RouteBinding::Live(LiveRoute::ViewportRenderFrame),
    },
    RouteSpec {
        constant: "GAME_VIEW_RENDER_FRAME",
        api: api::GAME_VIEW_RENDER_FRAME,
        kind: RouteKind::Query,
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
        binding: RouteBinding::Live(LiveRoute::GameViewRenderFrame),
    },
    RouteSpec {
        constant: "GAME_VIEW_PLAY",
        api: api::GAME_VIEW_PLAY,
        kind: RouteKind::CommandValue,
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
        notes: &["This route controls the same runtime instance shown by the shell."],
        binding: RouteBinding::Live(LiveRoute::GameViewPlay),
    },
    RouteSpec {
        constant: "GAME_VIEW_SEND_TEXT",
        api: api::GAME_VIEW_SEND_TEXT,
        kind: RouteKind::CommandValue,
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
        binding: RouteBinding::Live(LiveRoute::GameViewSendText),
    },
    RouteSpec {
        constant: "GAME_VIEW_SEND_INPUT",
        api: api::GAME_VIEW_SEND_INPUT,
        kind: RouteKind::CommandValue,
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
        binding: RouteBinding::Live(LiveRoute::GameViewSendInput),
    },
    RouteSpec {
        constant: "GAME_VIEW_INPUT_STATE",
        api: api::GAME_VIEW_INPUT_STATE,
        kind: RouteKind::Query,
        requirements: &[RouteRequirement::VisibleEditor, RouteRequirement::GameView],
        description: "Inspect the visible Game View runtime input state.",
        arguments: &[],
        result: "object runtime input state",
        refresh: &[],
        notes: &[],
        binding: RouteBinding::Live(LiveRoute::GameViewInputState),
    },
    RouteSpec {
        constant: "DOCK_SELECT_PANEL",
        api: api::DOCK_SELECT_PANEL,
        kind: RouteKind::CommandValue,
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
        binding: RouteBinding::Live(LiveRoute::DockSelectPanel),
    },
    RouteSpec {
        constant: "LIVE_SELECT_ASSET",
        api: api::LIVE_SELECT_ASSET,
        kind: RouteKind::CommandValue,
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
        binding: RouteBinding::Live(LiveRoute::SelectAsset),
    },
    RouteSpec {
        constant: "LIVE_TIMELINE_SCRUB",
        api: api::LIVE_TIMELINE_SCRUB,
        kind: RouteKind::CommandValue,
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
        binding: RouteBinding::Live(LiveRoute::TimelineScrub),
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
