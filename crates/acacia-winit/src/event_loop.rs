use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::task::{Poll, Waker};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};
#[cfg(target_arch = "wasm32")]
use std::{cell::Cell, rc::Rc};

#[cfg(any(not(target_os = "ios"), test))]
use acacia_app::AppExit;
#[cfg(target_arch = "wasm32")]
use acacia_app::WebCanvasResizePolicy;
#[cfg(test)]
use acacia_app::WebRenderScaleMode;
use acacia_app::{
    App, ApplicationFocus, ColorSpace, FrameDemand, FrameExecution, FrameWork, PlayerConfig, ShutdownFailure, Time,
    WindowMode,
};
use acacia_core::{CursorLockMode, Rect};
use acacia_ecs::{FixedTimestep, World};
use acacia_gpu::TextureStore;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::{Surface, SurfaceAlpha, SurfaceFrame};
use acacia_input_core::control_path::DeviceId;
use acacia_input_core::cursor::CursorState;
use acacia_input_core::pointer::PointerOperation;
use acacia_input_core::provider::{PendingInputProviders, QueuedInputEvent};
#[cfg(any(not(target_arch = "wasm32"), test))]
use acacia_input_core::raw::touch::MAX_FINGERS;
use acacia_input_core::types::ActionValue;
use acacia_render::{FrameTarget, FrameTargetKind, ScreenCaptureRequests};
use acacia_rhi::{Extent3d, TextureUsages};
use acacia_window::{
    CurrentRenderWindow, CursorIcon as AcaciaCursorIcon, PRIMARY_WINDOW_ID, PointerId, PointerKind,
    WindowAccessibility, WindowClipboardOutcome, WindowClipboardResult, WindowCommand, WindowCommands,
    WindowDescriptor, WindowEvent as AcaciaWindowEvent, WindowEventKind, WindowEvents, WindowId as AcaciaWindowId,
    WindowInputFrames, WindowPreparation, WindowState, WindowTextEvent, WindowTheme, Windows,
};
#[cfg(feature = "accessibility")]
use accesskit_winit::{Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
// `LogicalSize` feeds desktop windows and the explicit fixed-size web policy.
// Mobile lets the OS size the window to the device screen.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::PhysicalKey;
#[cfg(target_os = "android")]
use winit::platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp};
#[cfg(target_arch = "wasm32")]
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::{CursorGrabMode, CursorIcon, Fullscreen, Theme, Window, WindowId as WinitWindowId, WindowLevel};

#[derive(Debug, thiserror::Error)]
pub enum WinitError {
    #[error("event loop failed: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("application shutdown failed: {0}")]
    Shutdown(#[from] ShutdownFailure),
    #[error("event loop failed: {event_loop}; application shutdown also failed: {shutdown}")]
    EventLoopAndShutdown {
        #[source]
        event_loop: winit::error::EventLoopError,
        shutdown: ShutdownFailure,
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
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    Clipboard(AcaciaWindowId, WindowClipboardResult),
    #[cfg(not(target_arch = "wasm32"))]
    SurfaceReady(AcaciaWindowId),
    /// Pointer input a canvas listener read for the primary window, which
    /// winit does not report.
    #[cfg(target_arch = "wasm32")]
    WebPointer(WindowEventKind),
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

mod acquisition;
mod frame_timing;
mod surface_work;
use surface_work::{SurfaceRecovery, SurfaceWork};
mod clipboard;
mod input;
#[cfg(any(target_os = "ios", test))]
mod ios_scene;
#[cfg(any(
    target_os = "macos",
    all(target_os = "linux", any(feature = "x11", feature = "wayland")),
    test
))]
mod key_labels;
mod menu;
mod monitor;
mod pointer_conventions;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
use frame_timing::idle_control_flow;
#[cfg(test)]
use frame_timing::web_render_scale_from_values;
#[cfg(test)]
use frame_timing::{canvas_scale_factor_from_extents, physical_canvas_size};
#[cfg(any(not(target_arch = "wasm32"), test))]
use frame_timing::{native_frame_due, native_frame_interval};
pub use input::WinitInputProvider;
use input::{
    ALTGR_REPORTS_CTRL_ALT, SharedInputQueue, WinitInputQueue, is_command_chord, is_text_input, keycode_to_control_name,
};
#[cfg(any(not(target_arch = "wasm32"), test))]
use input::{TouchKind, allocate_touch_slot, emit_touch_control_events, touch_window_events};
use input::{pointer_left_window_event, wheel_window_event};
#[cfg(target_arch = "wasm32")]
use web::{WebFramePump, WebInputBridge, set_web_runtime_error, sync_canvas_backing_metrics};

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
    shutdown_failure: Option<ShutdownFailure>,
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

    fn observe_shutdown_failure(&mut self) -> Option<ShutdownFailure> {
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
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    event_proxy: EventLoopProxy<AcaciaEvent>,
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
}

#[cfg(feature = "accessibility")]
include!("event_loop/accessibility.rs");
include!("event_loop/app_state.rs");
include!("event_loop/windows.rs");
include!("event_loop/lifecycle.rs");
include!("event_loop/frame.rs");
include!("event_loop/pointer.rs");
include!("event_loop/handler.rs");
include!("event_loop/runner.rs");

#[cfg(test)]
#[path = "tests/event_loop/mod.rs"]
mod tests;
