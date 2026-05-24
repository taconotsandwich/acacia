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

/// Descriptor for creating a window. Built from PlayerConfig at startup.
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
pub struct WindowState {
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
}

impl Resource for WindowState {}

impl Default for WindowState {
    fn default() -> Self {
        Self {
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
        }
    }
}

impl WindowState {
    pub fn from_descriptor(descriptor: &WindowDescriptor) -> Self {
        Self {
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
        }
    }
}

/// Commands the engine can issue to the window backend.
pub enum WindowCommand {
    SetTitle(String),
    SetSize(u32, u32),
    SetFullscreen(FullscreenMode),
    SetResizable(bool),
    SetVsync(bool),
    SetCursorVisible(bool),
    SetCursorGrab(CursorLockMode),
    Close,
}

/// Queue for window commands (written by gameplay, consumed by backend).
#[derive(Default)]
pub struct WindowCommands {
    pub queue: Vec<WindowCommand>,
}

impl Resource for WindowCommands {}

impl WindowCommands {
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.queue.push(WindowCommand::SetTitle(title.into()));
    }

    pub fn set_size(&mut self, width: u32, height: u32) {
        self.queue.push(WindowCommand::SetSize(width, height));
    }

    pub fn set_fullscreen(&mut self, mode: FullscreenMode) {
        self.queue.push(WindowCommand::SetFullscreen(mode));
    }

    pub fn set_resizable(&mut self, resizable: bool) {
        self.queue.push(WindowCommand::SetResizable(resizable));
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.queue.push(WindowCommand::SetVsync(vsync));
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.queue.push(WindowCommand::SetCursorVisible(visible));
    }

    pub fn set_cursor_grab(&mut self, mode: CursorLockMode) {
        self.queue.push(WindowCommand::SetCursorGrab(mode));
    }

    pub fn close(&mut self) {
        self.queue.push(WindowCommand::Close);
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
    }

    #[test]
    fn window_commands_default_empty() {
        let cmds = WindowCommands::default();
        assert!(cmds.queue.is_empty());
    }
}
