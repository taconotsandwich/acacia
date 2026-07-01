use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::dock::bind::DockState;
use crate::viewport_contract::ViewportRenderer;

use super::build_jobs::BuildScriptsCompletion;
use super::play_session::PlaySessionState;
use super::viewport_preview::ViewportPreviewKey;

/// Shared handles the reflect loop borrows on the UI thread. Stored behind
/// `REFLECT` so `run_command` can reach the live renderer without threading it
/// through ~30 action closures.
pub(super) struct ReflectHandles {
    pub(super) renderer: Rc<RefCell<ViewportRenderer>>,
    pub(super) play_renderer: Rc<RefCell<ViewportRenderer>>,
    pub(super) playing: Rc<RefCell<bool>>,
    /// True while a timeline scrub owns the viewport (see `scrubbing` in `run`).
    /// `reflect_world_to_viewport` reads it to skip clobbering the previewed pose;
    /// `preview_timeline_at` / the scrub-end handler set and clear it.
    pub(super) scrubbing: Rc<RefCell<bool>>,
    pub(super) viewport_frame_requests: Rc<RefCell<u8>>,
    pub(super) asset_preview_frame_requests: Rc<RefCell<u8>>,
    pub(super) game_view_frame_requests: Rc<RefCell<u8>>,
    pub(super) active_viewport_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>>,
    pub(super) active_asset_preview_key: Rc<RefCell<Option<ViewportPreviewKey>>>,
}

thread_local! {
    /// Live-control handles the socket pump reaches on the UI thread. Set once at
    /// startup when `ACACIA_EDITOR_SHELL_SERVE` enables the control server; the
    /// `Send` closure posted from the transport thread reads them here so the
    /// `!Send` `Rc`s never cross a thread boundary (mirrors THUMBS / REFLECT).
    pub(super) static LIVE: RefCell<Option<LiveHandles>> = RefCell::new(None);
}

/// Handles the live-control pump borrows on the UI thread to drive the running
/// editor in response to wire requests: the host for edits, and the renderer /
/// play state for the live-only `render_frame` and `play` routes.
pub(super) struct LiveHandles {
    pub(super) host: Rc<RefCell<EditorHost>>,
    pub(super) renderer: Rc<RefCell<ViewportRenderer>>,
    pub(super) play_renderer: Rc<RefCell<ViewportRenderer>>,
    pub(super) dock: Rc<RefCell<DockState>>,
    pub(super) play_state: Rc<RefCell<PlaySessionState>>,
    pub(super) playing: Rc<RefCell<bool>>,
    pub(super) paused: Rc<RefCell<bool>>,
    pub(super) play_backend: Rc<RefCell<RuntimePlayBackend>>,
    pub(super) viewport_frame_requests: Rc<RefCell<u8>>,
    pub(super) game_view_frame_requests: Rc<RefCell<u8>>,
    pub(super) project_root: Rc<PathBuf>,
    pub(super) active_build: Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pub(super) build_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
}

/// Initial dock-area size used to seed the first solve before the window is
/// shown. The dock area's `changed` callbacks correct it to the real size on the
/// first layout pass. Derived from the window minimum minus the menu strip.
pub(super) const INITIAL_DOCK_W: f32 = 1100.0;
pub(super) const INITIAL_DOCK_H: f32 = 690.0;

/// Initial offscreen render size before Slint reports the real docked panel
/// rect. After startup, each viewport owns a physical-pixel render target that
/// tracks its visible content rect.
pub(super) const VIEWPORT_WIDTH: u32 = 1280;
pub(super) const VIEWPORT_HEIGHT: u32 = 720;
pub(super) const MAX_VIEWPORT_DEVICE_SIZE: u32 = 4096;
pub(super) const EDITOR_VIEWPORT_FRAME_INTERVAL_MS: u64 = 33;
pub(super) const VIEWPORT_SINGLE_FRAME_REQUEST: u8 = 1;
pub(super) const VIEWPORT_SETTLE_FRAME_REQUESTS: u8 = 8;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) const UI_PREVIEW_REFERENCE_WIDTH: u32 = 960;
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) const UI_PREVIEW_REFERENCE_HEIGHT: u32 = 448;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) enum UiDocumentPreviewMode {
    #[default]
    Document,
    Overlay,
    Camera2D,
    World2D,
}

#[cfg(feature = "editor-package-acacia-ui")]
impl UiDocumentPreviewMode {
    pub(super) fn from_bridge_value(value: i32) -> Self {
        match value {
            1 => Self::Overlay,
            2 => Self::Camera2D,
            3 => Self::World2D,
            _ => Self::Document,
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Overlay => "overlay",
            Self::Camera2D => "camera2d",
            Self::World2D => "world2d",
        }
    }

    pub(super) fn render_mode(self) -> &'static str {
        match self {
            Self::Document | Self::Overlay => "ScreenSpaceOverlay",
            Self::Camera2D => "ScreenSpaceCamera",
            Self::World2D => "WorldSpace",
        }
    }
}

/// Shell-local profiler panel state (UI-thread only). `selected` pins the detail
/// view to a frame number; when `follow_live` is set the panel follows the latest
/// frame instead. `enabled` mirrors the collection toggle. These are not editor
/// commands — profiler data is live engine telemetry, like the viewport image.
pub(super) struct ProfilerUiState {
    pub(super) selected: Option<u64>,
    pub(super) follow_live: bool,
    pub(super) enabled: bool,
}

impl Default for ProfilerUiState {
    fn default() -> Self {
        Self {
            selected: None,
            follow_live: true,
            enabled: true,
        }
    }
}
