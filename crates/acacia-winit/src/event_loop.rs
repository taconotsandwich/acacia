#[cfg(feature = "accessibility")]
mod accessibility;
mod acquisition;
mod app_state;
mod clipboard;
mod display;
mod frame;
mod frame_timing;
mod handler;
mod input;
#[cfg(any(target_os = "ios", test))]
mod ios_scene;
#[cfg(any(
    target_os = "macos",
    all(target_os = "linux", any(feature = "x11", feature = "wayland")),
    test
))]
mod key_labels;
mod lifecycle;
mod menu;
mod monitor;
mod monitors;
#[cfg(target_os = "macos")]
mod open_files;
mod pen_and_sensors;
mod platform_devices;
mod pointer;
mod pointer_conventions;
pub(crate) mod runner;
mod screen;
mod screen_awake;
mod surface_work;
mod system_preferences;
#[cfg(target_arch = "wasm32")]
mod web;
mod windows;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[cfg(any(not(target_os = "ios"), test))]
use acacia_app::AppExit;
use acacia_app::{App, FrameExecution, FrameWork, ShutdownError};
use acacia_core::Rect;
use acacia_core::WindowId as AcaciaWindowId;
use acacia_gpu::surface::Surface;
#[cfg(not(target_arch = "wasm32"))]
use acacia_input_core::raw::touch::MAX_FINGERS;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
use acacia_window::WindowClipboardResult;
#[cfg(target_arch = "wasm32")]
use acacia_window::WindowEventKind;
use acacia_window::{WindowCommand, WindowCommands, WindowEvent as AcaciaWindowEvent};
#[cfg(feature = "accessibility")]
use accesskit_winit::Event as AccessKitEvent;
#[cfg(not(target_arch = "wasm32"))]
use winit::dpi::PhysicalSize;
use winit::event_loop::EventLoopProxy;
use winit::window::{Window, WindowId as WinitWindowId};

use self::input::SharedInputQueue;
use self::surface_work::SurfaceWork;
#[cfg(target_arch = "wasm32")]
use self::web::{WebFramePump, WebInputBridge};

pub use input::WinitInputProvider;

#[derive(Debug, thiserror::Error)]
pub enum WinitError {
    #[error("event loop failed: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("application shutdown failed: {0}")]
    Shutdown(#[from] ShutdownError),
    #[error("event loop failed: {event_loop}; application shutdown also failed: {shutdown}")]
    EventLoopAndShutdown {
        #[source]
        event_loop: winit::error::EventLoopError,
        shutdown: ShutdownError,
    },
    #[error("failed to create window: {0}")]
    OsError(#[from] winit::error::OsError),
    #[error("GPU error: {0}")]
    Gpu(#[from] acacia_gpu::GpuError),
}

#[derive(Debug)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
enum AcaciaEvent {
    Redraw,
    #[cfg(target_os = "ios")]
    IosSceneChanged,
    #[cfg(target_os = "macos")]
    Menu(muda::MenuEvent),
    #[cfg(target_os = "macos")]
    ContextMenuClosed(AcaciaWindowId, acacia_window::WindowContextMenuId),
    #[cfg(target_os = "macos")]
    OpenFiles(Vec<std::path::PathBuf>),
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    Clipboard(AcaciaWindowId, WindowClipboardResult),
    #[cfg(not(target_arch = "wasm32"))]
    SurfaceReady(AcaciaWindowId),
    /// Pointer input a canvas listener read for the primary window, which
    /// winit does not report.
    #[cfg(target_arch = "wasm32")]
    WebPointer(WindowEventKind),
    /// Motion sensor opt-in state forwarded from `WinitInputProvider` to the
    /// browser main thread.
    #[cfg(target_arch = "wasm32")]
    WebMotionSensorsChanged,
    /// Drops retired browser motion-sensor JS closures after their callbacks
    /// return to the event loop.
    #[cfg(target_arch = "wasm32")]
    WebMotionCleanup,
    /// The desktop's settings portal stated its double-click interval, in
    /// seconds; None when it states none.
    #[cfg(target_os = "linux")]
    DoubleClickInterval(Option<f64>),
    /// A platform accessibility client woke up, or asked something of a window.
    #[cfg(feature = "accessibility")]
    Accessibility(AccessKitEvent),
}

#[cfg(feature = "accessibility")]
impl From<AccessKitEvent> for AcaciaEvent {
    fn from(event: AccessKitEvent) -> Self {
        Self::Accessibility(event)
    }
}

fn drain_window_commands_into_scratch(commands: &mut WindowCommands, scratch: &mut Vec<WindowCommand>) {
    scratch.clear();
    scratch.append(&mut commands.queue);
}

fn execution_for_work(work: FrameWork) -> Option<FrameExecution> {
    match (work.update, work.render) {
        (true, true) => Some(FrameExecution::UpdateAndRender),
        (true, false) => Some(FrameExecution::UpdateOnly),
        (false, true) => Some(FrameExecution::RenderOnly),
        (false, false) => None,
    }
}

/// Return the physical extent owned by the native render surface.
///
/// Winit defines `inner_size()` as the safe-area extent on iOS even though its
/// Metal-backed view covers the full window. Rendering into that smaller extent
/// leaves the combined top and bottom safe-area height unpainted at the bottom
/// of the view. Other native platforms use the content-area extent as before.
#[cfg(target_os = "ios")]
fn native_surface_size(window: &Window) -> PhysicalSize<u32> {
    window.outer_size()
}

#[cfg(all(not(target_os = "ios"), not(target_arch = "wasm32")))]
fn native_surface_size(window: &Window) -> PhysicalSize<u32> {
    window.inner_size()
}

#[cfg(any(not(target_os = "ios"), test))]
fn requested_exit_code(app: &App) -> Option<i32> {
    app.world.get_resource::<AppExit>().and_then(|exit| exit.exit_code())
}

struct AppOwner {
    app: Option<App>,
    shutdown_failure: Option<ShutdownError>,
    shutdown_failure_observed: bool,
}

impl AppOwner {
    fn new(app: App) -> Self {
        Self {
            app: Some(app),
            shutdown_failure: None,
            shutdown_failure_observed: false,
        }
    }

    fn shutdown(&mut self) {
        let Some(mut app) = self.app.take() else {
            return;
        };

        self.shutdown_failure = app.shutdown().err();
    }

    fn observe_shutdown_failure(&mut self) -> Option<ShutdownError> {
        self.shutdown();
        let failure = self.shutdown_failure.clone();
        self.shutdown_failure_observed |= failure.is_some();
        failure
    }
}

impl Deref for AppOwner {
    type Target = App;

    fn deref(&self) -> &Self::Target {
        self.app.as_ref().expect("winit app accessed after shutdown")
    }
}

impl DerefMut for AppOwner {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.app.as_mut().expect("winit app accessed after shutdown")
    }
}

impl Drop for AppOwner {
    fn drop(&mut self) {
        self.shutdown();
        if !self.shutdown_failure_observed
            && let Some(failure) = &self.shutdown_failure
        {
            tracing::error!(%failure, "application shutdown failed");
        }
    }
}

struct AcaciaApp {
    app: AppOwner,
    #[cfg(target_os = "ios")]
    scene_state: ios_scene::SceneState,
    #[cfg(target_os = "ios")]
    scene_key_window: Option<AcaciaWindowId>,
    #[cfg(target_os = "ios")]
    ios_lifecycle: ios_scene::IosLifecycleGate,
    #[cfg(target_os = "macos")]
    native_menu: menu::NativeMenu,
    #[cfg(target_os = "macos")]
    macos_dark_app_appearance: bool,
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    clipboard: Option<clipboard::DesktopClipboard>,
    windows: BTreeMap<AcaciaWindowId, Arc<Window>>,
    native_window_ids: HashMap<WinitWindowId, AcaciaWindowId>,
    surfaces: BTreeMap<AcaciaWindowId, Surface>,
    surface_work: BTreeMap<AcaciaWindowId, SurfaceWork>,
    /// Whether the platform reported something the next update reads.
    event_reported: Cell<bool>,
    event_proxy: Option<EventLoopProxy<AcaciaEvent>>,
    input_queue: SharedInputQueue,
    input_enabled: bool,
    window_command_scratch: Vec<WindowCommand>,
    /// Reused buffer for the backend events drained into the window input
    /// frames at each frame boundary.
    window_event_scratch: Vec<AcaciaWindowEvent>,
    /// Where each window last asked its platform candidate window to sit. The
    /// standing request survives focus loss, which withdraws the candidate
    /// window from the platform without forgetting where it belongs.
    candidate_areas: BTreeMap<AcaciaWindowId, Rect>,
    keyboard_modifiers: BTreeMap<AcaciaWindowId, winit::keyboard::ModifiersState>,
    /// Each window's platform accessibility adapter. A window gets one before
    /// it is first shown, which is the only moment AccessKit accepts it, and
    /// only where the platform has an adapter to give.
    #[cfg(feature = "accessibility")]
    accessibility: BTreeMap<AcaciaWindowId, accesskit_winit::Adapter>,
    #[cfg(not(target_arch = "wasm32"))]
    last_frame_start: Option<Instant>,
    /// Active when the `ACACIA_CAPTURE_*` env vars request a headless
    /// screenshot. Drives a CPU readback of the primary window's presented
    /// frame to a PNG, then exits. Native-only (the web path renders to a
    /// live canvas).
    #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
    capture: Option<crate::capture::FrameCapture>,
    /// Opt-in frame-time summary reporter armed from `LaunchValues` when
    /// `feature = "frame-timing"` is compiled in.
    #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
    frame_timing_report: Option<crate::frame_timing_report::FrameTimingReport>,
    /// Maps each active platform touch contact id to a stable finger slot for
    /// the contact's lifetime. Native (iOS/Android) only; the web path keeps its
    /// own slot table inside the pointer-event listeners.
    #[cfg(not(target_arch = "wasm32"))]
    touch_slots: [Option<u64>; MAX_FINGERS],
    #[cfg(any(not(target_arch = "wasm32"), test))]
    touch_positions: [[f32; 2]; MAX_FINGERS],
    #[cfg(target_arch = "wasm32")]
    canvas: Option<web_sys::HtmlCanvasElement>,
    #[cfg(target_arch = "wasm32")]
    pending_primary_surface: Option<Surface>,
    #[cfg(target_arch = "wasm32")]
    web_input_bridge: Option<WebInputBridge>,
    #[cfg(target_arch = "wasm32")]
    web_motion_sensors: Option<platform_devices::web_sensors::WebMotionSensors>,
    #[cfg(target_os = "windows")]
    windows_pen_hooks: BTreeMap<AcaciaWindowId, platform_devices::windows_pen::WindowsPenHook>,
    #[cfg(target_os = "ios")]
    ios_pen_hooks: BTreeMap<AcaciaWindowId, platform_devices::ios_pen::IosPenHook>,
    #[cfg(target_arch = "wasm32")]
    web_frame_pump: Option<WebFramePump>,
    /// Armed once per `requestAnimationFrame` tick by [`WebFramePump`] and
    /// consumed at the top of [`AcaciaApp::redraw`] so a frame renders at most
    /// once even when several redraw requests collapse into the same frame.
    #[cfg(target_arch = "wasm32")]
    web_frame_gate: Rc<Cell<bool>>,
    /// When the last web frame started, in seconds on the page clock. A hidden
    /// page's update-only frames are timed from it.
    #[cfg(target_arch = "wasm32")]
    web_last_frame_start: Option<f64>,
    /// The display server's key labels: X11 reads them again when a window
    /// gains focus, and Wayland when the compositor sends a new keymap.
    #[cfg(all(target_os = "linux", any(feature = "x11", feature = "wayland")))]
    key_labels: Option<key_labels::linux::LinuxKeyLabels>,
    /// Where the platform keeps its double-click limits, and the limits it
    /// stated when the app last started, resumed or gained focus.
    pointer_conventions: pointer_conventions::PointerConventions,
    /// The monitors last reported to the window model.
    monitors: monitors::ListedMonitors,
    /// Per-window keep-screen-awake requests and the platform wake assertion.
    screen_awake: screen_awake::ScreenAwakeTracker,
    /// The orientations windows asked for and the platform's screen reports.
    screen: screen::ScreenTracker,
    /// Whether an unsupported runtime window icon call already logged a warning.
    warned_window_icon_unsupported: bool,
}

#[cfg(test)]
#[path = "tests/event_loop/mod.rs"]
mod tests;
