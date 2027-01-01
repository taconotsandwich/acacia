use acacia_app::{PresentMode, WindowMode};
use acacia_core::{CursorLockMode, Rect, WindowId};
use acacia_ecs::Resource;
use acacia_input_core::raw::TextInputPurpose;

use crate::{
    CursorIcon, PRIMARY_WINDOW_ID, ScreenOrientations, VideoMode, WindowClipboardRequestId, WindowCursorImage,
    WindowDescriptor, WindowIconImage, WindowTheme,
};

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
    /// Minimum client area in physical pixels; `None` clears the constraint.
    SetMinSize {
        id: WindowId,
        size: Option<[u32; 2]>,
    },
    /// Maximum client area in physical pixels; `None` clears the constraint.
    SetMaxSize {
        id: WindowId,
        size: Option<[u32; 2]>,
    },
    /// Move the window so its client area's top-left corner sits at
    /// `position`, in desktop physical pixels.
    SetPosition {
        id: WindowId,
        position: [i32; 2],
    },
    SetMaximized {
        id: WindowId,
        maximized: bool,
    },
    /// Native unsaved-document indicator on platforms that provide one.
    SetDocumentEdited {
        id: WindowId,
        edited: bool,
    },
    SetFullscreen {
        id: WindowId,
        mode: WindowMode,
    },
    /// Move the window to the monitor [`Monitors`](crate::Monitors) lists
    /// under `name`: a fullscreen window covers it, any other is centred
    /// on it.
    SetMonitor {
        id: WindowId,
        name: String,
    },
    /// Put the window in exclusive fullscreen, holding its monitor in
    /// `mode`.
    SetVideoMode {
        id: WindowId,
        mode: VideoMode,
    },
    SetResizable {
        id: WindowId,
        resizable: bool,
    },
    SetPresentMode {
        id: WindowId,
        mode: PresentMode,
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
        icon: CursorIcon,
    },
    /// Draw this window's pointer as `image` instead of an icon. A later
    /// [`WindowCommand::SetCursorIcon`] puts an icon back.
    SetCursorImage {
        id: WindowId,
        image: WindowCursorImage,
    },
    SetTextInputEnabled {
        id: WindowId,
        enabled: bool,
    },
    SetTextInputPurpose {
        id: WindowId,
        purpose: TextInputPurpose,
    },
    /// Where this window's platform candidate window belongs, or `None` to
    /// forget the last position.
    SetImeCandidateArea {
        id: WindowId,
        area: Option<Rect>,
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
    /// Draw the user's eye to the window, as a flashing taskbar entry or a
    /// bouncing dock icon does, until it gains focus. A platform without
    /// such a signal ignores it.
    RequestAttention {
        id: WindowId,
    },
    Focus {
        id: WindowId,
    },
    SetTheme {
        id: WindowId,
        theme: WindowTheme,
    },
    /// Ask the platform to keep the display awake while this window is open,
    /// or release that request.
    SetKeepScreenAwake {
        id: WindowId,
        keep_awake: bool,
    },
    /// Set the window's icon to RGBA8 pixels, or `None` to restore the
    /// platform default icon.
    SetIcon {
        id: WindowId,
        icon: Option<WindowIconImage>,
    },
    /// Hold the window's screen to the orientations in `allowed`. A platform
    /// that cannot hold a screen to an orientation leaves it turning freely.
    SetAllowedOrientations {
        id: WindowId,
        allowed: ScreenOrientations,
    },
}

impl WindowCommand {
    /// The window the command is for.
    pub fn id(&self) -> WindowId {
        match self {
            Self::Create { id, .. }
            | Self::SetTitle { id, .. }
            | Self::SetSize { id, .. }
            | Self::SetMinSize { id, .. }
            | Self::SetMaxSize { id, .. }
            | Self::SetPosition { id, .. }
            | Self::SetMaximized { id, .. }
            | Self::SetDocumentEdited { id, .. }
            | Self::SetFullscreen { id, .. }
            | Self::SetMonitor { id, .. }
            | Self::SetVideoMode { id, .. }
            | Self::SetResizable { id, .. }
            | Self::SetPresentMode { id, .. }
            | Self::SetCursorVisible { id, .. }
            | Self::SetCursorGrab { id, .. }
            | Self::SetCursorIcon { id, .. }
            | Self::SetCursorImage { id, .. }
            | Self::SetTextInputEnabled { id, .. }
            | Self::SetTextInputPurpose { id, .. }
            | Self::SetImeCandidateArea { id, .. }
            | Self::ReadClipboardText { id, .. }
            | Self::WriteClipboardText { id, .. }
            | Self::RequestClose { id }
            | Self::RequestAttention { id }
            | Self::Focus { id }
            | Self::SetTheme { id, .. }
            | Self::SetKeepScreenAwake { id, .. }
            | Self::SetIcon { id, .. }
            | Self::SetAllowedOrientations { id, .. } => *id,
        }
    }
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
        self.queue.push(WindowCommand::SetSize { id, width, height });
    }

    pub fn set_min_size_for(&mut self, id: WindowId, size: Option<[u32; 2]>) {
        self.queue.push(WindowCommand::SetMinSize { id, size });
    }

    pub fn set_max_size_for(&mut self, id: WindowId, size: Option<[u32; 2]>) {
        self.queue.push(WindowCommand::SetMaxSize { id, size });
    }

    pub fn set_maximized_for(&mut self, id: WindowId, maximized: bool) {
        self.queue.push(WindowCommand::SetMaximized { id, maximized });
    }

    pub fn set_document_edited_for(&mut self, id: WindowId, edited: bool) {
        self.queue.push(WindowCommand::SetDocumentEdited { id, edited });
    }

    pub fn set_theme(&mut self, theme: WindowTheme) {
        self.set_theme_for(PRIMARY_WINDOW_ID, theme);
    }

    pub fn set_theme_for(&mut self, id: WindowId, theme: WindowTheme) {
        self.queue.push(WindowCommand::SetTheme { id, theme });
    }

    pub fn set_fullscreen(&mut self, mode: WindowMode) {
        self.set_fullscreen_for(PRIMARY_WINDOW_ID, mode);
    }

    pub fn set_fullscreen_for(&mut self, id: WindowId, mode: WindowMode) {
        self.queue.push(WindowCommand::SetFullscreen { id, mode });
    }

    pub fn set_resizable(&mut self, resizable: bool) {
        self.set_resizable_for(PRIMARY_WINDOW_ID, resizable);
    }

    pub fn set_resizable_for(&mut self, id: WindowId, resizable: bool) {
        self.queue.push(WindowCommand::SetResizable { id, resizable });
    }

    pub fn set_present_mode(&mut self, mode: PresentMode) {
        self.set_present_mode_for(PRIMARY_WINDOW_ID, mode);
    }

    pub fn set_present_mode_for(&mut self, id: WindowId, mode: PresentMode) {
        self.queue.push(WindowCommand::SetPresentMode { id, mode });
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.set_cursor_visible_for(PRIMARY_WINDOW_ID, visible);
    }

    pub fn set_cursor_visible_for(&mut self, id: WindowId, visible: bool) {
        self.queue.push(WindowCommand::SetCursorVisible { id, visible });
    }

    pub fn set_cursor_grab(&mut self, mode: CursorLockMode) {
        self.set_cursor_grab_for(PRIMARY_WINDOW_ID, mode);
    }

    pub fn set_cursor_grab_for(&mut self, id: WindowId, mode: CursorLockMode) {
        self.queue.push(WindowCommand::SetCursorGrab { id, mode });
    }

    pub fn set_cursor_icon(&mut self, icon: CursorIcon) {
        self.set_cursor_icon_for(PRIMARY_WINDOW_ID, icon);
    }

    pub fn set_cursor_icon_for(&mut self, id: WindowId, icon: CursorIcon) {
        self.queue.push(WindowCommand::SetCursorIcon { id, icon });
    }

    pub fn set_cursor_image_for(&mut self, id: WindowId, image: WindowCursorImage) {
        self.queue.push(WindowCommand::SetCursorImage { id, image });
    }

    pub fn set_text_input_enabled(&mut self, enabled: bool) {
        self.set_text_input_enabled_for(PRIMARY_WINDOW_ID, enabled);
    }

    pub fn set_text_input_enabled_for(&mut self, id: WindowId, enabled: bool) {
        self.queue.push(WindowCommand::SetTextInputEnabled { id, enabled });
    }

    pub fn set_text_input_purpose_for(&mut self, id: WindowId, purpose: TextInputPurpose) {
        self.queue.push(WindowCommand::SetTextInputPurpose { id, purpose });
    }

    pub fn set_ime_candidate_area(&mut self, area: Option<Rect>) {
        self.set_ime_candidate_area_for(PRIMARY_WINDOW_ID, area);
    }

    pub fn set_ime_candidate_area_for(&mut self, id: WindowId, area: Option<Rect>) {
        self.queue.push(WindowCommand::SetImeCandidateArea { id, area });
    }

    pub fn close(&mut self) {
        self.request_close_for(PRIMARY_WINDOW_ID);
    }

    pub fn request_close_for(&mut self, id: WindowId) {
        self.queue.push(WindowCommand::RequestClose { id });
    }

    /// Bring `PRIMARY_WINDOW_ID` forward and give it focus.
    pub fn focus(&mut self) {
        self.focus_for(PRIMARY_WINDOW_ID);
    }

    /// Bring window `id` forward and give it focus.
    pub fn focus_for(&mut self, id: WindowId) {
        self.queue.push(WindowCommand::Focus { id });
    }

    /// Ask the platform to keep the display awake while window `id` is open,
    /// or release that request.
    pub fn set_keep_screen_awake_for(&mut self, id: WindowId, keep_awake: bool) {
        self.queue.push(WindowCommand::SetKeepScreenAwake { id, keep_awake });
    }

    /// Set window `id`'s icon to `icon`, or `None` to restore the platform
    /// default icon.
    pub fn set_icon_for(&mut self, id: WindowId, icon: Option<WindowIconImage>) {
        self.queue.push(WindowCommand::SetIcon { id, icon });
    }

    /// Hold window `id`'s screen to the orientations in `allowed`.
    pub fn set_allowed_orientations_for(&mut self, id: WindowId, allowed: ScreenOrientations) {
        self.queue.push(WindowCommand::SetAllowedOrientations { id, allowed });
    }
}
