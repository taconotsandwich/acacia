use super::super::{action, ActionSpec, CaseKind};

pub(super) const ACTIONS: &[ActionSpec] = &[
    action(
        "play",
        "reject malformed keyboard key lists",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "play",
        "reject pointer input without coordinates or with malformed buttons",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "play",
        "deliver pointer coordinates and buttons to a runtime backend",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "render frame",
        &[
            CaseKind::Success,
            CaseKind::Failure,
            CaseKind::Unavailable,
            CaseKind::Artifact,
        ],
    ),
    action(
        "play",
        "preserve authored render components in play overlay",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "viewport",
        "map scaled overlay pointer coordinates into canvas layout space",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "viewport",
        "reload preview world without accumulating stale entities",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "viewport",
        "run preview console commands against the viewport world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "viewport",
        "verify GPU readback and resize in a real desktop session",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "tilemap",
        "compute orthogonal visible ranges for inside boundary and outside viewports",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "compute isometric visible ranges against brute-force intersection",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "pick the containing isometric diamond from local coordinates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "tilemap",
        "prepare partial viewport draw data and cull off-viewport maps",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "generate and update collision geometry from tile definitions",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "tilemap",
        "parse tilemap shaders and reject shader contract drift",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build Linux player",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build macOS player",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "reject invalid target or profile",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "device-smoke",
        "launch Android build once on a device or emulator",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "device-smoke",
        "launch iOS simulator build once",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "session-replay",
        "list and describe routes",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "session-replay",
        "dispatch malformed JSON and bad route requests",
        &[CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "session-replay",
        "persist mutations across session lines",
        &[CaseKind::Success, CaseKind::Replay, CaseKind::State],
    ),
    action(
        "session-replay",
        "record and replay session logs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "session-replay",
        "enforce max steps payload and project-root bounds",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "detect KDE graphical session",
        &[CaseKind::Success, CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject SSH-only session without DISPLAY or WAYLAND_DISPLAY",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject missing XDG_RUNTIME_DIR session bus",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject non-KDE desktop for strict KDE coverage",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject inconsistent KDE Wayland session variables",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "verify GPU adapter and viewport render readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "verify viewport resize readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "drive KDE window focus keyboard pointer canvas hit testing and text input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "inspect UI document style controls and linked CSS edits in KDE",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "select tilemap cells and verify viewport overlays in KDE",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "launch editor shell and detect window",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "dump accessibility tree",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "assert core panels and controls visible",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "drive project dialog node selection rename inspector panel switching and play controls",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "detect logged-in macOS GUI session",
        &[CaseKind::Success, CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "reject SSH-only session without logged-in GUI access",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "reject missing AppKit environment",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "verify Metal adapter and viewport render readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "verify viewport resize readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "drive native focus keyboard pointer canvas hit testing and text input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "inspect UI document style controls and linked CSS edits on macOS",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "select tilemap cells and verify viewport overlays on macOS",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "launch editor shell and detect native window",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "assert menu event loop focus keyboard and pointer delivery",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood",
        "open dogfood project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "dogfood",
        "build scripts and enter play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood-runtime",
        "compile dogfood chess runtime tests in a separate process",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood-runtime",
        "drive legal chess moves through the command channel",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "dogfood-runtime",
        "reject illegal chess moves through the command channel",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::State],
    ),
    action(
        "dogfood-runtime",
        "exercise runtime asset server window keyboard and mouse APIs from scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood",
        "send legal and illegal input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "dogfood",
        "step read save load and build Linux and macOS artifacts",
        &[
            CaseKind::Success,
            CaseKind::Failure,
            CaseKind::Replay,
            CaseKind::Artifact,
        ],
    ),
    action(
        "dogfood",
        "reject missing startup node file missing asset and broken script variants",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::Artifact],
    ),
];
