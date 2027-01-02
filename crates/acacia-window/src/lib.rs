#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use acacia_app::{PresentMode, WindowMode};
use acacia_core::engine::window_id_from_raw;
use acacia_core::{CursorLockMode, Rect, WindowId};
use acacia_ecs::Resource;
use acacia_input_core::PointerId;
use acacia_input_core::raw::TextInputPurpose;

mod accessibility;
mod clipboard;
mod close;
mod commands;
mod coordinates;
mod cursor;
mod file_dialog;
mod icon;
mod input;
mod logical_sizes;
mod menu;
mod monitor_writes;
mod monitors;
mod native;
mod open_files;
mod orientation;
mod player;
mod preparation;
mod system_preferences;
mod text;
mod text_claims;
mod writes;

#[cfg(feature = "input-injection")]
pub mod injection;
#[cfg(all(
    feature = "native-dialogs",
    not(feature = "server"),
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
pub mod native_dialogs;

pub use accessibility::{
    WindowAccessibility, WindowAccessibilityAction, WindowAccessibilityActions, WindowAccessibilityNode,
    WindowAccessibilityNodeId, WindowAccessibilityOrientation, WindowAccessibilityRequest, WindowAccessibilityRole,
    WindowAccessibilityTableInfo, WindowAccessibilityTextDirection, WindowAccessibilityTextPosition,
    WindowAccessibilityTextRun, WindowAccessibilityTextSelection, WindowAccessibilityTree, WindowAccessibilityUpdate,
    WindowAccessibilityValue,
};
pub use clipboard::{WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult};
pub use close::WindowCloseRequests;
pub use commands::{WindowCommand, WindowCommands};
pub use cursor::{
    CursorIcon, CursorMode, PointerCapabilities, PointerOperation, WindowCursorImage, report_input_cursor,
    sync_input_cursor_commands, take_input_cursor_appearance_commands, take_input_cursor_request,
};
pub use file_dialog::{
    FileDialogFilter, FileDialogOptions, WindowFileDialogError, WindowFileDialogId, WindowFileDialogMode,
    WindowFileDialogRequest, WindowFileDialogResult, WindowFileDialogs,
};
pub use icon::{WindowIconImage, WindowIcons};
pub use input::{
    PointerButtons, PointerKind, WindowButtonTransition, WindowDoubleClickConfig, WindowInputFrame, WindowInputFrames,
    WindowKeyModifiers, WindowKeyPress, WindowKeyTransition, WindowPointer, WindowPointerRay, WindowPointerSample,
    WindowWheel, WindowWheelPhase, WindowWheelUnit, sync_window_input_feed,
};
pub use menu::{
    WindowContextMenuError, WindowContextMenuId, WindowContextMenuRequest, WindowContextMenuResult, WindowMenu,
    WindowMenuEntry, WindowMenuItem, WindowMenus, WindowShortcut, WindowSystemMenuItem,
};
pub use monitors::{MonitorInfo, Monitors, MonitorsChangedEvent, VideoMode};
pub use native::{NativeWindow, NativeWindowHandle, NativeWindowHandles};
pub use orientation::{ScreenOrientation, ScreenOrientations};
pub use preparation::WindowPreparation;
pub use system_preferences::SystemPreferences;
pub use text::{WindowComposition, WindowTextEvent};
pub use text_claims::{TextInputClaim, TextInputClaims, TextInputOwner, claim_text_input};
pub use writes::WindowError;

// Demonstrator for the workspace-wide `server` Cargo feature. A server
// build leaves acacia-window out and elides the windowing surface
// entirely. This constant proves the feature gate compiles in both
// modes and is the canonical marker future cfg work hangs off of.
#[cfg(not(feature = "server"))]
pub const IS_HEADLESS_BUILD: bool = false;
#[cfg(feature = "server")]
pub const IS_HEADLESS_BUILD: bool = true;

pub const PRIMARY_WINDOW_ID: WindowId = WindowId::PRIMARY;

/// Window currently being rendered by the backend.
///
/// The runtime still renders the primary swapchain through the main render graph
/// today, but UI draw lists already carry a target window. This resource is the
/// render-pass filter that keeps primary/editor/game-view output deterministic
/// while the native window backend grows full per-window scene rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentRenderWindow(pub WindowId);

impl Resource for CurrentRenderWindow {}

impl Default for CurrentRenderWindow {
    fn default() -> Self {
        Self(PRIMARY_WINDOW_ID)
    }
}

/// Pointer button identity independent of the window backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
    Other,
    Back,
    Forward,
}

/// Low-level event emitted by the window backend with its originating window.
///
/// This is the platform exchange: the backend reports it, and the frame
/// boundary folds it into the originating window's [`WindowInputFrame`].
/// Pointer coordinates are physical window pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowEventKind {
    Resized {
        width: u32,
        height: u32,
    },
    Minimized(bool),
    Focused(bool),
    CloseRequested,
    KeyboardInput {
        control_path: String,
        pressed: bool,
    },
    PointerButton {
        pointer: PointerId,
        kind: PointerKind,
        button: PointerButton,
        pressed: bool,
    },
    PointerMoved {
        pointer: PointerId,
        kind: PointerKind,
        x: f32,
        y: f32,
        /// Contact pressure in `[0, 1]` when the device reports one. A device
        /// without a force sensor reports `None`; the pointer then derives its
        /// pressure from its held buttons.
        pressure: Option<f32>,
    },
    /// Three-dimensional pointer ray targeting world-space or XR UI, with optional
    /// backing 2D window coordinates `[x, y]`.
    PointerRayMoved {
        pointer: PointerId,
        kind: PointerKind,
        origin: [f32; 3],
        direction: [f32; 3],
        x: f32,
        y: f32,
        pressure: Option<f32>,
    },
    /// Wheel movement from one pointer. The deltas count in `unit`, and a
    /// positive delta moves the content under the pointer right and down.
    /// `phase` places the report in its gesture.
    PointerWheel {
        pointer: PointerId,
        kind: PointerKind,
        unit: WindowWheelUnit,
        phase: WindowWheelPhase,
        delta_x: f32,
        delta_y: f32,
    },
    /// The pointer left the window. A pointer holding a button stays the
    /// window's until it lets go, unless `ends_press` says leaving ended the
    /// press, as it does where the platform stops following a pointer the
    /// moment it leaves.
    PointerLeft {
        pointer: PointerId,
        ends_press: bool,
    },
    /// The platform took the pointer's press away before it lifted, as when
    /// a touch turns into a system gesture. Every button it held lets go as
    /// cancelled rather than released, and a touch or pen contact is over
    /// nothing from then on.
    PointerCancel {
        pointer: PointerId,
        kind: PointerKind,
    },
    /// Raw motion of the mouse, in the device's own units, as the platform
    /// reports it apart from the cursor. The backend reports it only to the
    /// focused window, and only while that window holds its cursor, where a
    /// locked cursor reports no positions.
    MouseMotion {
        delta_x: f32,
        delta_y: f32,
    },
    /// Committed text or a composition change reported for this window.
    Text(WindowTextEvent),
    /// The platform's answer to one clipboard exchange this window asked for.
    Clipboard(WindowClipboardResult),
    /// The user dropped the file or folder at this path on the window.
    FileDropped(String),
    /// The window's safe area, display cutouts, screen orientation or allowed
    /// orientations changed, as a rotation changes them. Reported once per
    /// change, after [`WindowState`] holds the new values.
    ScreenChanged,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowEvent {
    pub id: WindowId,
    pub kind: WindowEventKind,
}

/// Backend events waiting for the next frame boundary.
///
/// The backend appends as the platform reports; the frame boundary drains the
/// queue into [`WindowInputFrames`] before the schedule runs, so an event that
/// arrives mid-frame is retained for the next frame instead of being folded
/// into a frame nobody will read.
#[derive(Debug, Default, Clone)]
pub struct WindowEvents {
    pub queue: Vec<WindowEvent>,
}

impl Resource for WindowEvents {}

impl WindowEvents {
    pub fn push(&mut self, id: WindowId, kind: WindowEventKind) {
        self.queue.push(WindowEvent { id, kind });
    }

    pub fn drain(&mut self) -> impl Iterator<Item = WindowEvent> + '_ {
        self.queue.drain(..)
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }
}

/// The look of a window's frame and system controls, asked of the platform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WindowTheme {
    /// The look the operating system gives its own windows, followed as it
    /// changes.
    #[default]
    System,
    /// A light frame and controls.
    Light,
    /// A dark frame and controls.
    Dark,
}

/// The size of a window's client area in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

impl WindowSize {
    /// A size of `width` by `height` physical pixels.
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// Written as `1920x1080`.
impl fmt::Display for WindowSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

/// Descriptor for creating a window. Built from PlayerSettings at startup.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct WindowDescriptor {
    pub title: String,
    /// How large the client area is asked to be.
    pub size: WindowSize,
    pub resizable: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub click_through: bool,
    pub fit_primary_monitor: bool,
    pub always_on_top: bool,
    /// How the window fills its monitor.
    pub mode: WindowMode,
    /// How the window's frames reach the display. A surface that lacks this
    /// mode presents in the next one [`PresentMode`] lists for it.
    pub present_mode: PresentMode,
    pub cursor_visible: bool,
    /// How the cursor starts constrained relative to the window.
    pub cursor_lock_mode: CursorLockMode,
    pub theme: WindowTheme,
}

impl WindowDescriptor {
    /// Replaces [`Self::title`].
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Replaces [`Self::size`].
    pub fn with_size(mut self, size: WindowSize) -> Self {
        self.size = size;
        self
    }

    /// Replaces [`Self::resizable`].
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Replaces [`Self::transparent`].
    pub fn with_transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    /// Replaces [`Self::decorations`].
    pub fn with_decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }

    /// Replaces [`Self::click_through`].
    pub fn with_click_through(mut self, click_through: bool) -> Self {
        self.click_through = click_through;
        self
    }

    /// Replaces [`Self::fit_primary_monitor`].
    pub fn with_fit_primary_monitor(mut self, fit_primary_monitor: bool) -> Self {
        self.fit_primary_monitor = fit_primary_monitor;
        self
    }

    /// Replaces [`Self::always_on_top`].
    pub fn with_always_on_top(mut self, always_on_top: bool) -> Self {
        self.always_on_top = always_on_top;
        self
    }

    /// Replaces [`Self::mode`].
    pub fn with_mode(mut self, mode: WindowMode) -> Self {
        self.mode = mode;
        self
    }

    /// Replaces [`Self::present_mode`].
    pub fn with_present_mode(mut self, present_mode: PresentMode) -> Self {
        self.present_mode = present_mode;
        self
    }

    /// Replaces [`Self::cursor_visible`].
    pub fn with_cursor_visible(mut self, cursor_visible: bool) -> Self {
        self.cursor_visible = cursor_visible;
        self
    }

    /// Replaces [`Self::cursor_lock_mode`].
    pub fn with_cursor_lock_mode(mut self, cursor_lock_mode: CursorLockMode) -> Self {
        self.cursor_lock_mode = cursor_lock_mode;
        self
    }

    /// Replaces [`Self::theme`].
    pub fn with_theme(mut self, theme: WindowTheme) -> Self {
        self.theme = theme;
        self
    }
}

impl Default for WindowDescriptor {
    fn default() -> Self {
        Self {
            title: "Acacia".to_string(),
            size: WindowSize::new(1920, 1080),
            resizable: true,
            transparent: false,
            decorations: true,
            click_through: false,
            fit_primary_monitor: false,
            always_on_top: false,
            mode: WindowMode::Windowed,
            present_mode: PresentMode::On,
            cursor_visible: true,
            cursor_lock_mode: CursorLockMode::None,
            theme: WindowTheme::System,
        }
    }
}

/// The edges of a window that the platform draws its own furniture over.
///
/// A notch, a rounded corner, a home indicator or a system bar covers part of
/// the surface the application is given, and the platform reports how far in
/// from each edge the part it is free to use starts. A window with nothing
/// over it reports zero on all four sides, which is every desktop window and
/// every window a platform says nothing about.
///
/// The insets are physical pixels, the space every other measurement on
/// [`WindowState`] is stated in; a reader that works in layout pixels divides
/// them by the window's scale factor, exactly as it does its size.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct WindowSafeArea {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl WindowSafeArea {
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    /// Replaces [`Self::top`].
    pub fn with_top(mut self, top: f32) -> Self {
        self.top = top;
        self
    }

    /// Replaces [`Self::right`].
    pub fn with_right(mut self, right: f32) -> Self {
        self.right = right;
        self
    }

    /// Replaces [`Self::bottom`].
    pub fn with_bottom(mut self, bottom: f32) -> Self {
        self.bottom = bottom;
        self
    }

    /// Replaces [`Self::left`].
    pub fn with_left(mut self, left: f32) -> Self {
        self.left = left;
        self
    }
}

impl WindowSafeArea {
    /// A window nothing is drawn over.
    pub const NONE: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };
}

/// Runtime window state, updated by the backend each frame.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowState {
    pub id: WindowId,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    /// Content-area origin in desktop physical pixels, when the compositor
    /// exposes global coordinates. Wayland generally leaves this unavailable.
    pub desktop_origin: Option<[i32; 2]>,
    /// Physical pixels per inch of the monitor this window is on, measured
    /// from the size the monitor reports, or `None` where the platform does
    /// not say. Unlike `scale_factor`, which is the platform's convention for
    /// layout pixels, this is how large a pixel physically is.
    pub pixels_per_inch: Option<f32>,
    pub focused: bool,
    pub minimized: bool,
    /// Whether the window is maximized, as the platform last reported it.
    pub maximized: bool,
    /// The smallest client area the user can resize the window to, in
    /// physical pixels, or `None` when the window has no minimum.
    pub min_size: Option<[u32; 2]>,
    /// The largest client area the user can resize the window to, in
    /// physical pixels, or `None` when the window has no maximum.
    pub max_size: Option<[u32; 2]>,
    /// Seconds the oldest outstanding render request has waited for a frame
    /// to be submitted for presentation. Zero when idle or just presented;
    /// this is not a display scan-out timestamp or an OS overview detector.
    pub presentation_wait_seconds: f64,
    pub close_requested: bool,
    pub resized: bool,
    pub fullscreen: WindowMode,
    /// The name [`Monitors`] lists the window's monitor under, or `None`
    /// where the platform does not say or has not said yet.
    pub monitor: Option<String>,
    /// The video mode the window holds its monitor in while it is in
    /// exclusive fullscreen, and `None` in every other mode.
    pub video_mode: Option<VideoMode>,
    pub resizable: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub click_through: bool,
    pub fit_primary_monitor: bool,
    pub always_on_top: bool,
    /// The present mode asked of the window, which its surface may stand in
    /// for with the next one [`PresentMode`] lists.
    pub present_mode: PresentMode,
    /// Whether the window is asked to show its pointer, last by
    /// [`WindowCommand::SetCursorVisible`]. [`WindowState::shows_cursor`]
    /// says whether it does.
    pub cursor_visible: bool,
    pub cursor_grab: CursorLockMode,
    /// The shape the pointer takes over this window, last asked for by
    /// [`WindowCommand::SetCursorIcon`]. An image resets it to `Default`,
    /// so a pointer the `Hidden` shape hid shows with the image.
    pub cursor_icon: CursorIcon,
    /// The picture the pointer takes over this window instead of
    /// `cursor_icon`, last asked for by [`WindowCommand::SetCursorImage`] and
    /// cleared by the next [`WindowCommand::SetCursorIcon`].
    pub cursor_image: Option<WindowCursorImage>,
    pub text_input_enabled: bool,
    /// Where this window's platform candidate window currently stands, in
    /// physical pixels, or `None` while it has been told nothing. The backend
    /// writes back what it applied, so a consumer that positions the candidate
    /// window knows whether it has anything new to say.
    pub ime_candidate_area: Option<Rect>,
    /// How far in from each edge the platform leaves this window free to
    /// draw. Reported by the backend; zero on every surface that covers
    /// nothing.
    pub safe_area: WindowSafeArea,
    /// Semantic purpose of the active text input claim on this window.
    pub text_input_purpose: TextInputPurpose,
    /// Bottom inset occupied by a platform on-screen keyboard, in physical pixels.
    pub keyboard_inset_bottom: f32,
    /// Whether the platform's native touch on-screen keyboard is active.
    pub native_touch_osk_active: bool,
    /// The window's theme: the one it was given, or under
    /// [`WindowTheme::System`] the one the platform shows, once it says.
    pub theme: WindowTheme,
    /// Whether the platform is currently holding a keep-screen-awake request
    /// for this window. Updated by the backend to reflect what is applied, so
    /// it stays `false` on platforms that do not support keeping the screen
    /// awake.
    pub keep_screen_awake: bool,
    /// The parts of this window the display cannot show, a camera hole or a
    /// notch among them, as rectangles in physical pixels from the window's
    /// top-left corner. Reported by the backend; empty where the platform
    /// names none.
    pub display_cutouts: Vec<Rect>,
    /// How the platform says the screen is turned, or `None` where it does
    /// not say. [`WindowState::orientation`] answers either way.
    pub reported_orientation: Option<ScreenOrientation>,
    /// The orientations the platform lets this window's screen turn to.
    /// Updated by the backend to reflect what is applied, so it stays
    /// [`ScreenOrientations::ALL`] on platforms that cannot hold a screen to
    /// an orientation.
    pub allowed_orientations: ScreenOrientations,
}

impl Resource for WindowState {}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            id: PRIMARY_WINDOW_ID,
            title: "Acacia".to_string(),
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
            desktop_origin: None,
            pixels_per_inch: None,
            focused: true,
            minimized: false,
            maximized: false,
            min_size: None,
            max_size: None,
            presentation_wait_seconds: 0.0,
            close_requested: false,
            resized: false,
            fullscreen: WindowMode::Windowed,
            monitor: None,
            video_mode: None,
            resizable: true,
            transparent: false,
            decorations: true,
            click_through: false,
            fit_primary_monitor: false,
            always_on_top: false,
            present_mode: PresentMode::On,
            cursor_visible: true,
            cursor_grab: CursorLockMode::None,
            cursor_icon: CursorIcon::Default,
            cursor_image: None,
            text_input_enabled: false,
            text_input_purpose: TextInputPurpose::Text,
            ime_candidate_area: None,
            keyboard_inset_bottom: 0.0,
            native_touch_osk_active: false,
            safe_area: WindowSafeArea::NONE,
            theme: WindowTheme::System,
            keep_screen_awake: false,
            display_cutouts: Vec::new(),
            reported_orientation: None,
            allowed_orientations: ScreenOrientations::ALL,
        }
    }
}

impl WindowState {
    /// How the window's screen is turned: what the platform reports, or
    /// where it reports nothing, as on desktop and web, what the window's
    /// own shape says.
    pub fn orientation(&self) -> ScreenOrientation {
        self.reported_orientation
            .unwrap_or_else(|| orientation::orientation_of_size(self.width, self.height))
    }

    pub fn from_descriptor(descriptor: &WindowDescriptor) -> Self {
        Self::from_descriptor_for(PRIMARY_WINDOW_ID, descriptor)
    }

    pub fn from_descriptor_for(id: WindowId, descriptor: &WindowDescriptor) -> Self {
        let mut state = Self { id, ..Self::default() };
        state.describe(descriptor);
        state
    }

    /// Take what `descriptor` says of the window. A cursor grab holds only
    /// once a window has applied it, so it is not taken here.
    pub(crate) fn describe(&mut self, descriptor: &WindowDescriptor) {
        self.title.clone_from(&descriptor.title);
        self.width = descriptor.size.width;
        self.height = descriptor.size.height;
        self.fullscreen = descriptor.mode;
        self.resizable = descriptor.resizable;
        self.transparent = descriptor.transparent;
        self.decorations = descriptor.decorations;
        self.click_through = descriptor.click_through;
        self.fit_primary_monitor = descriptor.fit_primary_monitor;
        self.always_on_top = descriptor.always_on_top;
        self.present_mode = descriptor.present_mode;
        self.cursor_visible = descriptor.cursor_visible;
        self.theme = descriptor.theme;
    }
}

/// Runtime states for every window known to the engine.
#[derive(Debug, Clone)]
pub struct Windows {
    pub primary: WindowId,
    pub states: BTreeMap<WindowId, WindowState>,
    /// The number of the last id [`Self::create`] gave out.
    last_created: u64,
}

impl Resource for Windows {}

impl Default for Windows {
    fn default() -> Self {
        Self::from_primary(WindowState::default())
    }
}

impl Windows {
    pub fn from_primary(mut state: WindowState) -> Self {
        let primary = PRIMARY_WINDOW_ID;
        state.id = primary;
        let mut states = BTreeMap::new();
        states.insert(primary, state);
        Self {
            primary,
            states,
            last_created: primary.value(),
        }
    }

    pub fn primary(&self) -> Option<&WindowState> {
        self.states.get(&self.primary)
    }

    pub fn primary_mut(&mut self) -> Option<&mut WindowState> {
        self.states.get_mut(&self.primary)
    }

    pub fn get(&self, id: WindowId) -> Option<&WindowState> {
        self.states.get(&id)
    }

    pub fn get_mut(&mut self, id: WindowId) -> Option<&mut WindowState> {
        self.states.get_mut(&id)
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.states.contains_key(&id)
    }

    /// Whether any window is focused. This is application focus: it stays true
    /// while focus moves from one window of this app to another, and only the
    /// zero/non-zero edges are a change the application as a whole sees.
    pub fn any_focused(&self) -> bool {
        self.states.values().any(|state| state.focused)
    }

    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.states.keys().copied()
    }

    pub fn insert(&mut self, mut state: WindowState) -> Option<WindowState> {
        if state.id == self.primary {
            state.id = self.primary;
        }
        self.states.insert(state.id, state)
    }

    pub fn create(&mut self, descriptor: &WindowDescriptor) -> WindowId {
        let id = self.allocate_id();
        self.states.insert(id, WindowState::from_descriptor_for(id, descriptor));
        id
    }

    pub fn remove(&mut self, id: WindowId) -> Option<WindowState> {
        if id == self.primary {
            return None;
        }
        self.states.remove(&id)
    }

    pub fn sync_primary_state(&mut self, state: &WindowState) {
        let mut state = state.clone();
        state.id = self.primary;
        self.states.insert(self.primary, state);
    }

    /// An id above every one given out and every one listed, so the id of a
    /// closed window never names another.
    fn allocate_id(&mut self) -> WindowId {
        let listed = self.states.keys().next_back().map_or(0, |id| id.value());
        self.last_created = self
            .last_created
            .max(listed)
            .checked_add(1)
            .expect("a game opens fewer than 2^64 windows");
        window_id_from_raw(self.last_created)
    }
}

pub mod engine;
pub mod script;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
