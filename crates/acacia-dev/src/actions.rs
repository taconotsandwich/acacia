use serde_json::{json, Value};

#[path = "actions/coverage_map.rs"]
mod coverage_map;

pub(crate) use coverage_map::action_coverage;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaseKind {
    Success,
    Failure,
    UndoRedo,
    State,
    Replay,
    Artifact,
    Unavailable,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ActionSpec {
    pub(crate) category: &'static str,
    pub(crate) action: &'static str,
    pub(crate) cases: &'static [CaseKind],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CoverageStatus {
    Covered,
    Deferred,
    NotImplemented,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ActionCoverage {
    pub(crate) status: CoverageStatus,
    pub(crate) tiers: &'static [&'static str],
    pub(crate) detail: &'static str,
}

pub(crate) const TIERS_NONE: &[&str] = &[];
pub(crate) const TIERS_EDITOR: &[&str] = &["editor"];
pub(crate) const TIERS_EDITOR_REPLAY: &[&str] = &["editor", "replay"];
pub(crate) const TIERS_EDITOR_CORECLR_DOGFOOD_RUNTIME: &[&str] =
    &["editor", "coreclr", "dogfood-runtime"];
pub(crate) const TIERS_UI_DOC_EDITOR: &[&str] = &["ui-doc", "editor"];
pub(crate) const TIERS_INPUT_CORECLR: &[&str] = &["input", "coreclr"];
pub(crate) const TIERS_VIEWPORT: &[&str] = &["viewport"];
pub(crate) const TIERS_VIEWPORT_GPU_SHELL: &[&str] = &["viewport", "gpu-shell"];
pub(crate) const TIERS_TILEMAP: &[&str] = &["tilemap"];
pub(crate) const TIERS_REPLAY: &[&str] = &["replay"];
pub(crate) const TIERS_CORECLR_DOGFOOD_RUNTIME: &[&str] = &["coreclr", "dogfood-runtime"];
pub(crate) const TIERS_GPU_RUNTIME: &[&str] = &["gpu-runtime"];
pub(crate) const TIERS_RELEASE: &[&str] = &["release"];
pub(crate) const TIERS_BUILD_MATRIX: &[&str] = &["build-matrix"];
pub(crate) const TIERS_DEVICE_SMOKE: &[&str] = &["device-smoke"];
pub(crate) const TIERS_UI_LINUX: &[&str] = &["ui-linux"];
pub(crate) const TIERS_UI_MAC: &[&str] = &["ui-mac"];
pub(crate) const TIERS_NATIVE_UI: &[&str] = &["ui-linux", "ui-mac"];
pub(crate) const TIERS_DOGFOOD: &[&str] = &["dogfood"];
pub(crate) const TIERS_DOGFOOD_RUNTIME: &[&str] = &["dogfood-runtime"];
pub(crate) const UNMAPPED_COVERAGE_DETAIL: &str =
    "No local verifier mapping has been recorded for this action.";

pub(crate) const ACTIONS: &[ActionSpec] = &[
    action(
        "project",
        "create project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "reject invalid project path/name",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "open existing project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "open missing or invalid project",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "register recent project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "remove recent project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "save all",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "dirty state transitions",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action("world", "new world", &[CaseKind::Success, CaseKind::State]),
    action(
        "world",
        "open world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world as",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "close world",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "world",
        "reject path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "world",
        "reload after save",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "create 3D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create 2D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create general node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reject mixed-dimension parenting",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "hierarchy",
        "rename node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "duplicate node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "delete node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reparent node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reorder node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "enable or disable node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "multi-select and clear selection",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "find node by name",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "get transform",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "set 3D transform",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "set 2D transform through route",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "reject transform on general node",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "transform",
        "reject malformed transform",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "inspector",
        "list attachable components",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "inspector",
        "attach component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "remove component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reject unknown or dimension-mismatched component",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "inspector",
        "set primitive field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set enum field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set bool field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set vector color or reference field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "clear reference",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "edit array field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reset and revert component properties",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "create script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "scripts",
        "attach or detach script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "set script field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "reload scripts with lock and pending states",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "contain script exceptions",
        &[CaseKind::Failure, CaseKind::Artifact, CaseKind::State],
    ),
    action(
        "assets",
        "refresh assets",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create or delete folder",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "reject asset path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "assets",
        "import or reimport asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create primitive mesh material data asset UI document animation clip",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "rename move or delete asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "search labels dependencies and preview metadata",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "prepare authoring IDs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "insert panel label and button templates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject duplicate missing IDs and malformed HTML",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "set element field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set linked stylesheet selector or declaration field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set element CSS property across inline embedded and linked sources",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject non-local non-CSS or missing stylesheet href",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "reject missing element unsupported field and invalid CSS property",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "undo and redo markup stylesheet and style-property edits",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "console-jobs",
        "get clear pause collapse and clear-on-play console",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "console-jobs",
        "execute known and unknown console commands",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "console-jobs",
        "enqueue and run jobs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "enter pause step and exit play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "read play state snapshot",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "send command keyboard and pointer input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "reject keyboard input without a runtime backend",
        &[CaseKind::Failure, CaseKind::State],
    ),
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

const fn action(
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
) -> ActionSpec {
    ActionSpec {
        category,
        action,
        cases,
    }
}

pub(crate) fn actions_json() -> Value {
    json!({
        "actions": ACTIONS.iter().map(action_json).collect::<Vec<_>>(),
    })
}

fn action_json(spec: &ActionSpec) -> Value {
    let coverage = action_coverage(spec);
    json!({
        "category": spec.category,
        "action": spec.action,
        "cases": spec.cases.iter().map(|case| case.label()).collect::<Vec<_>>(),
        "coverage": {
            "status": coverage.status.label(),
            "tiers": coverage.tiers.to_vec(),
            "detail": coverage.detail,
        },
    })
}

pub(crate) fn print_actions(show_coverage: bool) {
    let mut current = "";
    for spec in ACTIONS {
        if spec.category != current {
            current = spec.category;
            println!("{current}:");
        }
        let cases = spec
            .cases
            .iter()
            .map(|case| case.label())
            .collect::<Vec<_>>()
            .join(", ");
        println!("  - {} [{}]", spec.action, cases);
        if show_coverage {
            let coverage = action_coverage(spec);
            println!(
                "    coverage: {} via {}",
                coverage.status.label(),
                tier_list(coverage.tiers)
            );
            println!("    detail: {}", coverage.detail);
        }
    }
}

impl CaseKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::UndoRedo => "undo-redo",
            Self::State => "state",
            Self::Replay => "replay",
            Self::Artifact => "artifact",
            Self::Unavailable => "unavailable",
        }
    }

    #[cfg(test)]
    pub(crate) fn is_non_happy_path(self) -> bool {
        !matches!(self, Self::Success)
    }
}

impl CoverageStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Covered => "covered",
            Self::Deferred => "deferred",
            Self::NotImplemented => "not-implemented",
        }
    }
}

fn tier_list(tiers: &[&str]) -> String {
    if tiers.is_empty() {
        "none".to_string()
    } else {
        tiers.join(", ")
    }
}
