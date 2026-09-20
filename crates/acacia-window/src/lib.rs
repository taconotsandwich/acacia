use std::collections::BTreeMap;

use acacia_app::{CursorLockMode, FullscreenMode};
use acacia_ecs::Resource;

mod accessibility;
mod clipboard;
mod close;
mod coordinates;
mod cursor;
mod input;
mod text;

#[cfg(feature = "input-injection")]
pub mod injection;

pub use accessibility::{
    WindowAccessibility, WindowAccessibilityAction, WindowAccessibilityActions,
    WindowAccessibilityNode, WindowAccessibilityNodeId, WindowAccessibilityOrientation,
    WindowAccessibilityRequest, WindowAccessibilityRole, WindowAccessibilityTableInfo,
    WindowAccessibilityTree, WindowAccessibilityUpdate, WindowAccessibilityValue,
};
pub use clipboard::{WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult};
pub use close::WindowCloseRequests;
pub use cursor::{pointer_grab, PointerCapabilities, PointerOperation, WindowCursorIcon};
pub use input::{
    WindowButtonTransition, WindowInputFrame, WindowInputFrames, WindowKeyTransition,
    WindowMouseButtons, WindowPointer, WindowPointerId, WindowPointerKind,
};
pub use text::{WindowCandidateArea, WindowComposition, WindowTextEvent};

// W7: demonstrator for the workspace-wide `server` Cargo feature
// (the design notes Build and Deployment). acacia-window is
// on the `ServerPlugins` exclusion list -- a real server build will
// elide the windowing surface entirely. This constant proves the
// feature gate compiles in both modes and is the canonical marker
// future cfg work hangs off of.
#[cfg(not(feature = "server"))]
pub const IS_HEADLESS_BUILD: bool = false;
#[cfg(feature = "server")]
pub const IS_HEADLESS_BUILD: bool = true;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(pub u64);

impl WindowId {
    pub const PRIMARY: Self = Self(0);

    pub fn is_primary(self) -> bool {
        self == Self::PRIMARY
    }
}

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

/// Mouse button identity that is independent of the window backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMouseButton {
    Left,
    Right,
    Middle,
    Other,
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
        pointer: WindowPointerId,
        kind: WindowPointerKind,
        button: WindowMouseButton,
        pressed: bool,
    },
    PointerMoved {
        pointer: WindowPointerId,
        kind: WindowPointerKind,
        x: f32,
        y: f32,
        /// Contact pressure in `[0, 1]` when the device reports one. A device
        /// without a force sensor reports `None`; the pointer then derives its
        /// pressure from its held buttons.
        pressure: Option<f32>,
    },
    PointerWheel {
        pointer: WindowPointerId,
        kind: WindowPointerKind,
        delta_x: f32,
        delta_y: f32,
    },
    /// Committed text or a composition change reported for this window.
    Text(WindowTextEvent),
    /// The platform's answer to one clipboard exchange this window asked for.
    Clipboard(WindowClipboardResult),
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

/// Descriptor for creating a window. Built from PlayerConfig at startup.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowDescriptor {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub click_through: bool,
    pub fit_primary_monitor: bool,
    pub always_on_top: bool,
    pub fullscreen: FullscreenMode,
    pub vsync: bool,
    pub cursor_visible: bool,
    pub cursor_grab: CursorLockMode,
}

impl Default for WindowDescriptor {
    fn default() -> Self {
        Self {
            title: "Acacia".to_string(),
            width: 1920,
            height: 1080,
            resizable: true,
            transparent: false,
            decorations: true,
            click_through: false,
            fit_primary_monitor: false,
            always_on_top: false,
            fullscreen: FullscreenMode::Windowed,
            vsync: true,
            cursor_visible: true,
            cursor_grab: CursorLockMode::None,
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
pub struct WindowSafeArea {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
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
    pub focused: bool,
    pub minimized: bool,
    /// Seconds the oldest outstanding render request has waited for a frame
    /// to be submitted for presentation. Zero when idle or just presented;
    /// this is not a display scan-out timestamp or an OS overview detector.
    pub presentation_wait_seconds: f64,
    pub close_requested: bool,
    pub resized: bool,
    pub fullscreen: FullscreenMode,
    pub resizable: bool,
    pub transparent: bool,
    pub decorations: bool,
    pub click_through: bool,
    pub fit_primary_monitor: bool,
    pub always_on_top: bool,
    pub vsync: bool,
    pub cursor_visible: bool,
    pub cursor_grab: CursorLockMode,
    /// The shape the pointer takes over this window, last asked for by
    /// [`WindowCommand::SetCursorIcon`].
    pub cursor_icon: WindowCursorIcon,
    pub text_input_enabled: bool,
    /// Where this window's platform candidate window currently stands, in
    /// physical pixels, or `None` while it has been told nothing. The backend
    /// writes back what it applied, so a consumer that positions the candidate
    /// window knows whether it has anything new to say.
    pub ime_candidate_area: Option<WindowCandidateArea>,
    /// How far in from each edge the platform leaves this window free to
    /// draw. Reported by the backend; zero on every surface that covers
    /// nothing.
    pub safe_area: WindowSafeArea,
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
            focused: true,
            minimized: false,
            presentation_wait_seconds: 0.0,
            close_requested: false,
            resized: false,
            fullscreen: FullscreenMode::Windowed,
            resizable: true,
            transparent: false,
            decorations: true,
            click_through: false,
            fit_primary_monitor: false,
            always_on_top: false,
            vsync: true,
            cursor_visible: true,
            cursor_grab: CursorLockMode::None,
            cursor_icon: WindowCursorIcon::Default,
            text_input_enabled: false,
            ime_candidate_area: None,
            safe_area: WindowSafeArea::NONE,
        }
    }
}

impl WindowState {
    pub fn from_descriptor(descriptor: &WindowDescriptor) -> Self {
        Self::from_descriptor_for(PRIMARY_WINDOW_ID, descriptor)
    }

    pub fn from_descriptor_for(id: WindowId, descriptor: &WindowDescriptor) -> Self {
        Self {
            id,
            title: descriptor.title.clone(),
            width: descriptor.width,
            height: descriptor.height,
            scale_factor: 1.0,
            desktop_origin: None,
            focused: true,
            minimized: false,
            presentation_wait_seconds: 0.0,
            close_requested: false,
            resized: false,
            fullscreen: descriptor.fullscreen,
            resizable: descriptor.resizable,
            transparent: descriptor.transparent,
            decorations: descriptor.decorations,
            click_through: descriptor.click_through,
            fit_primary_monitor: descriptor.fit_primary_monitor,
            always_on_top: descriptor.always_on_top,
            vsync: descriptor.vsync,
            cursor_visible: descriptor.cursor_visible,
            cursor_grab: descriptor.cursor_grab,
            cursor_icon: WindowCursorIcon::Default,
            text_input_enabled: false,
            ime_candidate_area: None,
            safe_area: WindowSafeArea::NONE,
        }
    }
}

/// Runtime states for every window known to the engine.
#[derive(Debug, Clone)]
pub struct Windows {
    pub primary: WindowId,
    pub states: BTreeMap<WindowId, WindowState>,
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
        Self { primary, states }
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
        self.states
            .insert(id, WindowState::from_descriptor_for(id, descriptor));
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

    fn allocate_id(&self) -> WindowId {
        let mut next = self
            .states
            .keys()
            .map(|id| id.0)
            .max()
            .unwrap_or(PRIMARY_WINDOW_ID.0)
            .saturating_add(1)
            .max(1);
        while self.states.contains_key(&WindowId(next)) {
            next = next.saturating_add(1);
            if next == u64::MAX {
                next = 1;
            }
        }
        WindowId(next)
    }
}

/// Commands the engine can issue to the window backend.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowCommand {
    Create {
        id: WindowId,
        descriptor: WindowDescriptor,
    },
    SetTitle {
        id: WindowId,
        title: String,
    },
    SetSize {
        id: WindowId,
        width: u32,
        height: u32,
    },
    SetFullscreen {
        id: WindowId,
        mode: FullscreenMode,
    },
    SetResizable {
        id: WindowId,
        resizable: bool,
    },
    SetVsync {
        id: WindowId,
        vsync: bool,
    },
    SetCursorVisible {
        id: WindowId,
        visible: bool,
    },
    SetCursorGrab {
        id: WindowId,
        mode: CursorLockMode,
    },
    /// Draw this window's pointer as `icon`. Queued by whoever resolves what
    /// the pointer is over, and only when the answer changes.
    SetCursorIcon {
        id: WindowId,
        icon: WindowCursorIcon,
    },
    SetTextInputEnabled {
        id: WindowId,
        enabled: bool,
    },
    /// Where this window's platform candidate window belongs, or `None` to
    /// forget the last position.
    SetImeCandidateArea {
        id: WindowId,
        area: Option<WindowCandidateArea>,
    },
    /// Read this window's clipboard as text. Queued by
    /// [`WindowInputFrames::read_clipboard_text`], which also retains the
    /// request so the answer has somewhere to land.
    ReadClipboardText {
        id: WindowId,
        request: WindowClipboardRequestId,
    },
    /// Put `text` on this window's clipboard. Queued by
    /// [`WindowInputFrames::write_clipboard_text`].
    WriteClipboardText {
        id: WindowId,
        request: WindowClipboardRequestId,
        text: String,
    },
    RequestClose {
        id: WindowId,
    },
}

/// Queue for window commands (written by gameplay, consumed by backend).
#[derive(Default)]
pub struct WindowCommands {
    pub queue: Vec<WindowCommand>,
}

impl Resource for WindowCommands {}

impl WindowCommands {
    pub fn create_for(&mut self, id: WindowId, descriptor: WindowDescriptor) {
        self.queue.push(WindowCommand::Create { id, descriptor });
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        self.set_title_for(PRIMARY_WINDOW_ID, title);
    }

    pub fn set_title_for(&mut self, id: WindowId, title: impl Into<String>) {
        self.queue.push(WindowCommand::SetTitle {
            id,
            title: title.into(),
        });
    }

    pub fn set_size(&mut self, width: u32, height: u32) {
        self.set_size_for(PRIMARY_WINDOW_ID, width, height);
    }

    pub fn set_size_for(&mut self, id: WindowId, width: u32, height: u32) {
        self.queue
            .push(WindowCommand::SetSize { id, width, height });
    }

    pub fn set_fullscreen(&mut self, mode: FullscreenMode) {
        self.set_fullscreen_for(PRIMARY_WINDOW_ID, mode);
    }

    pub fn set_fullscreen_for(&mut self, id: WindowId, mode: FullscreenMode) {
        self.queue.push(WindowCommand::SetFullscreen { id, mode });
    }

    pub fn set_resizable(&mut self, resizable: bool) {
        self.set_resizable_for(PRIMARY_WINDOW_ID, resizable);
    }

    pub fn set_resizable_for(&mut self, id: WindowId, resizable: bool) {
        self.queue
            .push(WindowCommand::SetResizable { id, resizable });
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.set_vsync_for(PRIMARY_WINDOW_ID, vsync);
    }

    pub fn set_vsync_for(&mut self, id: WindowId, vsync: bool) {
        self.queue.push(WindowCommand::SetVsync { id, vsync });
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.set_cursor_visible_for(PRIMARY_WINDOW_ID, visible);
    }

    pub fn set_cursor_visible_for(&mut self, id: WindowId, visible: bool) {
        self.queue
            .push(WindowCommand::SetCursorVisible { id, visible });
    }

    pub fn set_cursor_grab(&mut self, mode: CursorLockMode) {
        self.set_cursor_grab_for(PRIMARY_WINDOW_ID, mode);
    }

    pub fn set_cursor_grab_for(&mut self, id: WindowId, mode: CursorLockMode) {
        self.queue.push(WindowCommand::SetCursorGrab { id, mode });
    }

    pub fn set_cursor_icon(&mut self, icon: WindowCursorIcon) {
        self.set_cursor_icon_for(PRIMARY_WINDOW_ID, icon);
    }

    pub fn set_cursor_icon_for(&mut self, id: WindowId, icon: WindowCursorIcon) {
        self.queue.push(WindowCommand::SetCursorIcon { id, icon });
    }

    pub fn set_text_input_enabled(&mut self, enabled: bool) {
        self.set_text_input_enabled_for(PRIMARY_WINDOW_ID, enabled);
    }

    pub fn set_text_input_enabled_for(&mut self, id: WindowId, enabled: bool) {
        self.queue
            .push(WindowCommand::SetTextInputEnabled { id, enabled });
    }

    pub fn set_ime_candidate_area(&mut self, area: Option<WindowCandidateArea>) {
        self.set_ime_candidate_area_for(PRIMARY_WINDOW_ID, area);
    }

    pub fn set_ime_candidate_area_for(&mut self, id: WindowId, area: Option<WindowCandidateArea>) {
        self.queue
            .push(WindowCommand::SetImeCandidateArea { id, area });
    }

    pub fn close(&mut self) {
        self.request_close_for(PRIMARY_WINDOW_ID);
    }

    pub fn request_close_for(&mut self, id: WindowId) {
        self.queue.push(WindowCommand::RequestClose { id });
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
