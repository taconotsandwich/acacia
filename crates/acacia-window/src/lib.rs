use std::collections::BTreeMap;

use acacia_app::{CursorLockMode, FullscreenMode};
use acacia_ecs::Resource;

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
/// Gameplay input still flows through `acacia-input`; this queue is the
/// windowing foundation for APIs that need to distinguish focus, close, resize,
/// and raw pointer/key events per window before UI targeting is finalized.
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
    MouseInput {
        button: WindowMouseButton,
        pressed: bool,
    },
    CursorMoved {
        x: f32,
        y: f32,
    },
    MouseWheel {
        delta_x: f32,
        delta_y: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowEvent {
    pub id: WindowId,
    pub kind: WindowEventKind,
}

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
            fullscreen: FullscreenMode::Windowed,
            vsync: true,
            cursor_visible: true,
            cursor_grab: CursorLockMode::None,
        }
    }
}

/// Runtime window state, updated by the backend each frame.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowState {
    pub id: WindowId,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub focused: bool,
    pub minimized: bool,
    pub close_requested: bool,
    pub resized: bool,
    pub fullscreen: FullscreenMode,
    pub resizable: bool,
    pub vsync: bool,
    pub cursor_visible: bool,
    pub cursor_grab: CursorLockMode,
    pub text_input_enabled: bool,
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
            focused: true,
            minimized: false,
            close_requested: false,
            resized: false,
            fullscreen: FullscreenMode::Windowed,
            resizable: true,
            vsync: true,
            cursor_visible: true,
            cursor_grab: CursorLockMode::None,
            text_input_enabled: false,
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
            focused: true,
            minimized: false,
            close_requested: false,
            resized: false,
            fullscreen: descriptor.fullscreen,
            resizable: descriptor.resizable,
            vsync: descriptor.vsync,
            cursor_visible: descriptor.cursor_visible,
            cursor_grab: descriptor.cursor_grab,
            text_input_enabled: false,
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
    SetTextInputEnabled {
        id: WindowId,
        enabled: bool,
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

    pub fn set_text_input_enabled(&mut self, enabled: bool) {
        self.set_text_input_enabled_for(PRIMARY_WINDOW_ID, enabled);
    }

    pub fn set_text_input_enabled_for(&mut self, id: WindowId, enabled: bool) {
        self.queue
            .push(WindowCommand::SetTextInputEnabled { id, enabled });
    }

    pub fn close(&mut self) {
        self.request_close_for(PRIMARY_WINDOW_ID);
    }

    pub fn request_close_for(&mut self, id: WindowId) {
        self.queue.push(WindowCommand::RequestClose { id });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_descriptor_default() {
        let desc = WindowDescriptor::default();
        assert_eq!(desc.title, "Acacia");
        assert_eq!(desc.width, 1920);
        assert_eq!(desc.height, 1080);
        assert!(desc.resizable);
        assert_eq!(desc.fullscreen, FullscreenMode::Windowed);
        assert!(desc.vsync);
        assert!(desc.cursor_visible);
        assert_eq!(desc.cursor_grab, CursorLockMode::None);
    }

    #[test]
    fn window_state_default() {
        let state = WindowState::default();
        assert_eq!(state.id, PRIMARY_WINDOW_ID);
        assert_eq!(state.title, "Acacia");
        assert_eq!(state.width, 1920);
        assert!(state.focused);
        assert!(!state.close_requested);
        assert!(!state.resized);
        assert_eq!(state.fullscreen, FullscreenMode::Windowed);
        assert!(state.resizable);
        assert!(state.vsync);
        assert!(state.cursor_visible);
        assert_eq!(state.cursor_grab, CursorLockMode::None);
        assert!(!state.text_input_enabled);
    }

    #[test]
    fn window_state_from_descriptor_copies_runtime_defaults() {
        let desc = WindowDescriptor {
            title: "Game".to_string(),
            width: 1280,
            height: 720,
            resizable: false,
            fullscreen: FullscreenMode::Borderless,
            vsync: false,
            cursor_visible: false,
            cursor_grab: CursorLockMode::Locked,
        };

        let state = WindowState::from_descriptor(&desc);

        assert_eq!(state.id, PRIMARY_WINDOW_ID);
        assert_eq!(state.title, "Game");
        assert_eq!(state.width, 1280);
        assert_eq!(state.height, 720);
        assert!(!state.resizable);
        assert_eq!(state.fullscreen, FullscreenMode::Borderless);
        assert!(!state.vsync);
        assert!(!state.cursor_visible);
        assert_eq!(state.cursor_grab, CursorLockMode::Locked);
    }

    #[test]
    fn windows_default_contains_primary_window() {
        let windows = Windows::default();
        assert_eq!(windows.primary, PRIMARY_WINDOW_ID);
        assert_eq!(windows.len(), 1);
        assert!(windows.contains(PRIMARY_WINDOW_ID));
        assert_eq!(windows.primary().unwrap().id, PRIMARY_WINDOW_ID);
    }

    #[test]
    fn windows_create_allocates_non_primary_ids() {
        let mut windows = Windows::default();
        let descriptor = WindowDescriptor {
            title: "Tool".to_string(),
            width: 640,
            height: 480,
            ..WindowDescriptor::default()
        };

        let id = windows.create(&descriptor);

        assert_ne!(id, PRIMARY_WINDOW_ID);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows.get(id).unwrap().title, "Tool");
        assert_eq!(windows.get(id).unwrap().width, 640);
    }

    #[test]
    fn windows_remove_drops_secondary_but_keeps_primary() {
        let mut windows = Windows::default();
        let descriptor = WindowDescriptor {
            title: "Tool".to_string(),
            width: 640,
            height: 480,
            ..WindowDescriptor::default()
        };
        let id = windows.create(&descriptor);

        let removed = windows.remove(id);

        assert!(removed.is_some());
        assert!(!windows.contains(id));
        assert_eq!(windows.len(), 1);
        assert!(windows.remove(PRIMARY_WINDOW_ID).is_none());
        assert!(windows.contains(PRIMARY_WINDOW_ID));
    }

    #[test]
    fn window_commands_queue() {
        let mut cmds = WindowCommands::default();
        cmds.set_title("Test");
        cmds.set_size(800, 600);
        cmds.set_fullscreen(FullscreenMode::Borderless);
        cmds.set_resizable(false);
        cmds.set_vsync(false);
        cmds.set_cursor_visible(false);
        cmds.close();
        assert_eq!(cmds.queue.len(), 7);
        assert!(matches!(
            cmds.queue[1],
            WindowCommand::SetSize {
                id: PRIMARY_WINDOW_ID,
                width: 800,
                height: 600
            }
        ));
        assert!(matches!(
            cmds.queue[6],
            WindowCommand::RequestClose {
                id: PRIMARY_WINDOW_ID
            }
        ));
    }

    #[test]
    fn targeted_window_commands_preserve_id() {
        let id = WindowId(42);
        let mut cmds = WindowCommands::default();

        cmds.set_title_for(id, "Inspector");
        cmds.set_size_for(id, 320, 240);
        cmds.request_close_for(id);

        assert!(matches!(
            &cmds.queue[0],
            WindowCommand::SetTitle {
                id: command_id,
                title
            } if *command_id == id && title == "Inspector"
        ));
        assert!(matches!(
            cmds.queue[1],
            WindowCommand::SetSize {
                id: command_id,
                width: 320,
                height: 240
            } if command_id == id
        ));
        assert!(matches!(
            cmds.queue[2],
            WindowCommand::RequestClose { id: command_id } if command_id == id
        ));
    }

    #[test]
    fn window_commands_default_empty() {
        let cmds = WindowCommands::default();
        assert!(cmds.queue.is_empty());
    }

    #[test]
    fn window_events_queue_preserves_window_ids() {
        let mut events = WindowEvents::default();
        events.push(
            WindowId(7),
            WindowEventKind::Resized {
                width: 800,
                height: 600,
            },
        );
        events.push(WindowId(2), WindowEventKind::Focused(false));

        let drained: Vec<_> = events.drain().collect();

        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].id, WindowId(7));
        assert_eq!(
            drained[0].kind,
            WindowEventKind::Resized {
                width: 800,
                height: 600
            }
        );
        assert_eq!(drained[1].id, WindowId(2));
        assert_eq!(drained[1].kind, WindowEventKind::Focused(false));
        assert!(events.queue.is_empty());
    }
}
