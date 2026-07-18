use super::{
    ActionCoverage, ActionSpec, CoverageStatus, TIERS_CORECLR_DOGFOOD_RUNTIME, TIERS_DOGFOOD,
    TIERS_DOGFOOD_RUNTIME, TIERS_EDITOR, TIERS_EDITOR_CORECLR_DOGFOOD_RUNTIME, TIERS_EDITOR_REPLAY,
    TIERS_GPU_RUNTIME, TIERS_INPUT_CORECLR, TIERS_NATIVE_UI, TIERS_NONE, TIERS_RELEASE,
    TIERS_REPLAY, TIERS_TILEMAP, TIERS_UI_DOC_EDITOR, TIERS_UI_LINUX, TIERS_UI_MAC, TIERS_VIEWPORT,
    TIERS_VIEWPORT_GPU_SHELL, UNMAPPED_COVERAGE_DETAIL,
};

fn covered(tiers: &'static [&'static str], detail: &'static str) -> ActionCoverage {
    ActionCoverage {
        status: CoverageStatus::Covered,
        tiers,
        detail,
    }
}

fn deferred(tiers: &'static [&'static str], detail: &'static str) -> ActionCoverage {
    ActionCoverage {
        status: CoverageStatus::Deferred,
        tiers,
        detail,
    }
}

fn not_implemented(detail: &'static str) -> ActionCoverage {
    ActionCoverage {
        status: CoverageStatus::NotImplemented,
        tiers: TIERS_NONE,
        detail,
    }
}

pub(crate) fn action_coverage(spec: &ActionSpec) -> ActionCoverage {
    match spec.category {
        "project" => covered(
            TIERS_EDITOR_REPLAY,
            "Headless editor workflow and CLI session tests cover project lifecycle, validation errors, state changes, and replayable request artifacts.",
        ),
        "world" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover world creation, open/save/close behavior, reload, and path validation.",
        ),
        "hierarchy" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover hierarchy mutation, selection, validation failures, and undo/redo behavior.",
        ),
        "transform" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover transform reads/writes, dimension rules, malformed payloads, and undo/redo behavior.",
        ),
        "inspector" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover component attach/remove, field editing, reference handling, validation, and undo/redo behavior.",
        ),
        "scripts" => covered(
            TIERS_EDITOR_CORECLR_DOGFOOD_RUNTIME,
            "Editor workflow tests cover script authoring routes; CoreCLR and dogfood-runtime tiers cover build/play execution paths.",
        ),
        "assets" => covered(
            TIERS_EDITOR,
            "Editor workflow tests cover asset registry state, folder and file mutations, traversal rejection, metadata, and committed scaffold asset checks.",
        ),
        "ui-document" => covered(
            TIERS_UI_DOC_EDITOR,
            "The ui-doc tier and editor workflow tests cover authoring IDs, markup/style mutations, linked CSS validation, and undo/redo behavior.",
        ),
        "console-jobs" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover console state, command dispatch, job queue transitions, and failure artifacts.",
        ),
        "play" => play_action_coverage(spec.action),
        "viewport" => viewport_action_coverage(spec.action),
        "tilemap" => covered(
            TIERS_TILEMAP,
            "The tilemap tier covers visible ranges, isometric picking, viewport draw prep, collision geometry, and shader contract parsing.",
        ),
        "build" => build_action_coverage(spec.action),
        "session-replay" => covered(
            TIERS_REPLAY,
            "The replay tier covers route inventory, malformed requests, persisted session lines, recorded replay, and payload/root bounds.",
        ),
        "linux-ui" => linux_ui_action_coverage(spec.action),
        "mac-ui" => mac_ui_action_coverage(spec.action),
        "device-smoke" => device_smoke_action_coverage(spec.action),
        "dogfood" => dogfood_action_coverage(spec.action),
        "dogfood-runtime" => dogfood_runtime_action_coverage(spec.action),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn play_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "enter pause step and exit play" | "read play state snapshot" => covered(
            TIERS_INPUT_CORECLR,
            "Input and CoreCLR tiers cover headless play state changes and snapshot reads.",
        ),
        "send command keyboard and pointer input"
        | "reject keyboard input without a runtime backend"
        | "reject malformed keyboard key lists"
        | "reject pointer input without coordinates or with malformed buttons"
        | "deliver pointer coordinates and buttons to a runtime backend" => covered(
            TIERS_INPUT_CORECLR,
            "The input tier validates keyboard and pointer routes; CoreCLR input injection proves keyboard state reaches scripts.",
        ),
        "render frame" | "preserve authored render components in play overlay" => covered(
            TIERS_GPU_RUNTIME,
            "The gpu-runtime tier renders frames offscreen, reads back image artifacts, and preserves UI overlay rendering without a native window.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn viewport_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "map scaled overlay pointer coordinates into canvas layout space" => covered(
            TIERS_VIEWPORT,
            "The viewport tier covers scaled overlay pointer mapping through the UI canvas layout tests.",
        ),
        "reload preview world without accumulating stale entities"
        | "run preview console commands against the viewport world" => covered(
            TIERS_VIEWPORT_GPU_SHELL,
            "The viewport and gpu-shell tiers cover headless viewport world reloads and command execution against the preview world.",
        ),
        "verify GPU readback and resize in a real desktop session" => deferred(
            TIERS_NATIVE_UI,
            "Headless GPU readback and shell viewport tests are wired, but proving a live GPU-backed editor window is deferred to real KDE/macOS GUI sessions.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn build_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "build scripts" => covered(
            TIERS_CORECLR_DOGFOOD_RUNTIME,
            "CoreCLR and dogfood-runtime tiers compile scripts and run isolated script-backed play tests.",
        ),
        "reject invalid target or profile" => covered(
            TIERS_RELEASE,
            "The release tier runs target/profile contract tests before release builds.",
        ),
        "build Linux player" | "build macOS player" => deferred(
            TIERS_NONE,
            "The canonical samples/core, samples/2d-minimal, and samples/3d-minimal projects are inspectable, but no verifier tier builds Linux or macOS player artifacts from them yet.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn device_smoke_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "launch Android build once on a device or emulator"
        | "launch iOS simulator build once" => deferred(
            TIERS_NONE,
            "The canonical samples/core, samples/2d-minimal, and samples/3d-minimal projects are inspectable, but no verifier tier launches their builds on Android or iOS yet.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn linux_ui_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "detect KDE graphical session"
        | "reject SSH-only session without DISPLAY or WAYLAND_DISPLAY"
        | "reject missing XDG_RUNTIME_DIR session bus"
        | "reject non-KDE desktop for strict KDE coverage"
        | "reject inconsistent KDE Wayland session variables" => deferred(
            TIERS_UI_LINUX,
            "The ui-linux tier has explicit KDE preflight probes, but successful native evidence is deferred until a real KDE GUI session is available.",
        ),
        "verify GPU adapter and viewport render readback" | "verify viewport resize readback" => deferred(
            TIERS_UI_LINUX,
            "The ui-linux tier is wired to gated viewport readback checks; live KDE swapchain/window evidence is still deferred to a real KDE desktop.",
        ),
        "drive KDE window focus keyboard pointer canvas hit testing and text input"
        | "inspect UI document style controls and linked CSS edits in KDE"
        | "select tilemap cells and verify viewport overlays in KDE"
        | "launch editor shell and detect window"
        | "dump accessibility tree"
        | "assert core panels and controls visible"
        | "drive project dialog node selection rename inspector panel switching and play controls" => deferred(
            TIERS_UI_LINUX,
            "No committed native KDE automation driver exists yet; this must be completed from a real KDE desktop session.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn mac_ui_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "detect logged-in macOS GUI session"
        | "reject SSH-only session without logged-in GUI access"
        | "reject missing AppKit environment" => covered(
            TIERS_UI_MAC,
            "The ui-mac tier has explicit GUI preflight probes for logged-in AppKit-capable macOS sessions and SSH-only/missing-environment rejection.",
        ),
        "verify Metal adapter and viewport render readback" | "verify viewport resize readback" => covered(
            TIERS_UI_MAC,
            "The ui-mac tier runs gated macOS viewport readback and resize checks on a logged-in macOS GUI host.",
        ),
        "drive native focus keyboard pointer canvas hit testing and text input"
        | "launch editor shell and detect native window"
        | "assert menu event loop focus keyboard and pointer delivery" => covered(
            TIERS_UI_MAC,
            "The ui-mac tier builds the editor .app bundle, launches a real macOS window with a live control socket, validates focus/menu/accessibility/screenshot/file-dialog lifecycle through System Events, and drives native mouse/key events into the Game View with runtime input readback.",
        ),
        "inspect UI document style controls and linked CSS edits on macOS"
        | "select tilemap cells and verify viewport overlays on macOS" => deferred(
            TIERS_UI_MAC,
            "The ui-mac tier now validates the real app window and native input loop, but explicit native UI document editing and tilemap cell workflows are still deferred.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn dogfood_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "open dogfood project" => deferred(
            TIERS_DOGFOOD,
            "The dogfood tier runs isolated backend client/server conformance; just inspect validates samples/core, samples/2d-minimal, and samples/3d-minimal, but the tier does not open one as a dogfood project.",
        ),
        "build scripts and enter play"
        | "send legal and illegal input"
        | "reject missing startup node file missing asset and broken script variants" => deferred(
            TIERS_DOGFOOD,
            "The dogfood tier runs isolated backend client/server conformance, while the canonical samples are covered by just inspect; it does not exercise these scripted play and failure variants.",
        ),
        "step read save load and build Linux and macOS artifacts" => deferred(
            TIERS_DOGFOOD,
            "The dogfood tier runs isolated backend client/server conformance; it does not step, persist, or build player artifacts from samples/core, samples/2d-minimal, or samples/3d-minimal.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn dogfood_runtime_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "compile dogfood chess runtime tests in a separate process"
        | "drive legal chess moves through the command channel"
        | "reject illegal chess moves through the command channel" => deferred(
            TIERS_DOGFOOD_RUNTIME,
            "The dogfood-runtime tier compiles and runs the isolated CoreCLR runtime API probe based on samples/3d-minimal; it does not contain a chess command-channel scenario.",
        ),
        "exercise runtime asset server window keyboard and mouse APIs from scripts" => covered(
            TIERS_DOGFOOD_RUNTIME,
            "The dogfood-runtime tier compiles and runs an isolated CoreCLR probe based on samples/3d-minimal for script-visible asset-server diagnostics, window metadata, keyboard state, and pointer state.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}
