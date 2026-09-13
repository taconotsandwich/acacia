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
pub(super) const EDITOR_VIEWPORT_FRAME_INTERVAL_MS: u64 = 33;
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
