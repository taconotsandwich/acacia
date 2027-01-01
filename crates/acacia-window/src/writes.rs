//! What a script reads of a window and the writes it makes to one, checked and
//! then applied, so the C ABI and the Rust script API take one path.

use acacia_core::TextureKind;
use acacia_ecs::World;
use acacia_input_core::cursor::CursorError;
use acacia_input_core::pointer::UnsupportedPointerOperation;

use crate::monitor_writes::{check_monitor_command, record_monitor_command};
use crate::{
    Monitors, PRIMARY_WINDOW_ID, PointerCapabilities, PointerOperation, ScreenOrientations, VideoMode, WindowCommand,
    WindowCommands, WindowDescriptor, WindowInputFrame, WindowInputFrames, WindowState, Windows,
};
use acacia_core::WindowId;

/// Why a window refused what a script asked of it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WindowError {
    /// No window has the id, or the window has closed.
    #[error("window id not found")]
    UnknownWindow(WindowId),
    /// The world lacks the named resource, which the window plugin installs.
    #[error("the world has no {0}, which windows need")]
    MissingResource(&'static str),
    /// A title that is empty or only whitespace.
    #[error("window title must not be empty")]
    EmptyTitle,
    /// A width or height of zero.
    #[error("window size must be greater than zero")]
    EmptySize,
    /// The platform's pointer cannot do what the write asks; the message
    /// names the operation.
    #[error("{0}")]
    UnsupportedPointer(String),
    /// The platform refused a clipboard exchange, or has no clipboard for the
    /// window.
    #[error("the clipboard is unavailable to the window")]
    ClipboardUnavailable,
    /// The window lost focus before the platform answered a clipboard
    /// exchange.
    #[error("the window lost focus before the clipboard answered")]
    ClipboardFocusLost,
    /// A cursor hotspot that is not a finite number of pixels.
    #[error("cursor hotspot coordinates must be finite")]
    NonFiniteHotspot,
    /// The engine draws no cursor of its own.
    #[error("the engine has no software cursor; use CursorMode::Auto")]
    UnsupportedSoftwareCursor,
    /// A render texture cannot be a cursor picture: it holds no CPU pixels.
    #[error("a {0:?} texture holds no CPU pixels and cannot be a cursor")]
    NoCpuPixels(TextureKind),
    /// No monitor the platform reports has the name.
    #[error("no monitor is named {0:?}")]
    UnknownMonitor(String),
    /// The platform does not say where the named monitor is, so a window
    /// that is not fullscreen cannot be moved to it.
    #[error("the platform does not say where monitor {0:?} is, so only a fullscreen window can move to it")]
    UnknownMonitorPosition(String),
    /// The window's monitor does not list the video mode.
    #[error(
        "the window's monitor lists no video mode {}x{} at {} mHz",
        .0.width, .0.height, .0.refresh_rate_millihertz
    )]
    UnsupportedVideoMode(VideoMode),
    /// The window's monitor lists no video modes at all: the platform has
    /// no exclusive fullscreen for it.
    #[error("the window's monitor lists no video modes, so it has no exclusive fullscreen")]
    UnsupportedExclusiveFullscreen,
    /// Native file dialogs are unavailable on this platform or host.
    #[error("native file dialogs are unavailable on this platform or host")]
    FileDialogUnavailable,
    /// Another file dialog is already open for this window.
    #[error("a file dialog is already open for this window")]
    FileDialogBusy,
    /// A file dialog filter has an empty name, empty extension list, or
    /// malformed extension (extensions must omit the leading dot; `*` alone
    /// matches every file).
    #[error("{0}")]
    InvalidFileDialogFilter(String),
    /// A path returned by the platform file dialog is not valid UTF-8.
    #[error("the selected file path is not valid UTF-8")]
    InvalidFileDialogPath,
    /// A cursor picture or a window icon from a texture requires
    /// `acacia-rendering`.
    #[error("cursor and window icon textures require the acacia-rendering package")]
    RenderingUnavailable,
    /// The window icon texture cannot be converted into a window icon.
    #[error("{0}")]
    UnsupportedWindowIcon(String),
    /// A set of allowed orientations that holds none.
    #[error("the allowed orientations must hold at least one orientation")]
    EmptyOrientations,
}

impl From<UnsupportedPointerOperation> for WindowError {
    fn from(error: UnsupportedPointerOperation) -> Self {
        Self::UnsupportedPointer(error.to_string())
    }
}

/// Why the input system refused a cursor picture, as a window's error.
impl From<CursorError> for WindowError {
    fn from(error: CursorError) -> Self {
        match error {
            CursorError::NonFiniteHotspot => Self::NonFiniteHotspot,
            CursorError::SoftwareCursorUnsupported => Self::UnsupportedSoftwareCursor,
            CursorError::NoCpuPixels(kind) => Self::NoCpuPixels(kind),
            CursorError::CustomImagesUnsupported => Self::UnsupportedPointer(error.to_string()),
            CursorError::RenderingUnavailable => Self::RenderingUnavailable,
        }
    }
}

/// The number of `error` in the C ABI and in C# `WindowError`.
pub fn window_error_code(error: &WindowError) -> u8 {
    match error {
        WindowError::UnknownWindow(_) => 0,
        WindowError::MissingResource(_) => 1,
        WindowError::EmptyTitle => 2,
        WindowError::EmptySize => 3,
        WindowError::UnsupportedPointer(_) => 4,
        WindowError::ClipboardUnavailable => 5,
        WindowError::ClipboardFocusLost => 6,
        WindowError::NonFiniteHotspot => 7,
        WindowError::UnsupportedSoftwareCursor => 8,
        WindowError::NoCpuPixels(_) => 9,
        WindowError::UnknownMonitor(_) => 10,
        WindowError::UnknownMonitorPosition(_) => 11,
        WindowError::UnsupportedVideoMode(_) => 12,
        WindowError::UnsupportedExclusiveFullscreen => 13,
        WindowError::FileDialogUnavailable => 14,
        WindowError::FileDialogBusy => 15,
        WindowError::InvalidFileDialogFilter(_) => 16,
        WindowError::InvalidFileDialogPath => 17,
        WindowError::RenderingUnavailable => 18,
        WindowError::UnsupportedWindowIcon(_) => 19,
        WindowError::EmptyOrientations => 20,
    }
}

/// A write to a window that [`check_window_command`] accepted.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedWindowCommand(pub(crate) WindowCommand);

impl CheckedWindowCommand {
    /// The window the write is for.
    pub fn id(&self) -> WindowId {
        self.0.id()
    }
}

/// A window description that [`check_create_window`] accepted.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedWindowDescriptor(WindowDescriptor);

/// The paths of the files and folders dropped on window `id` this frame, in
/// the order the platform reported them, or `None` when the game has no such
/// window, as [`read_window_state`] judges it.
pub fn read_dropped_files<'a>(
    windows: Option<&Windows>,
    primary: Option<&WindowState>,
    frames: Option<&'a WindowInputFrames>,
    id: WindowId,
) -> Option<&'a [String]> {
    read_window_state(windows, primary, id, |_| ())?;
    Some(
        frames
            .and_then(|frames| frames.get(id))
            .map_or(&[], WindowInputFrame::dropped_files),
    )
}

/// Read the state of window `id` as the game sees it this frame: its entry in
/// `windows`, or for the primary window the `primary` mirror, or the default
/// window in a world that has neither. `None` when the game has no such window.
pub fn read_window_state<T>(
    windows: Option<&Windows>,
    primary: Option<&WindowState>,
    id: WindowId,
    read: impl FnOnce(&WindowState) -> T,
) -> Option<T> {
    let primary_id = match windows {
        Some(windows) => {
            if let Some(state) = windows.get(id) {
                return Some(read(state));
            }
            windows.primary
        }
        None => PRIMARY_WINDOW_ID,
    };
    if id != primary_id {
        return None;
    }
    Some(match primary {
        Some(state) => read(state),
        None => read(&WindowState::default()),
    })
}

/// The ids of every window the game has, or only the primary one in a world
/// without a window list.
pub fn window_ids(windows: Option<&Windows>) -> Vec<WindowId> {
    match windows {
        Some(windows) => windows.ids().collect(),
        None => vec![PRIMARY_WINDOW_ID],
    }
}

/// Check the values `command` writes, which need no window to judge: a
/// title must hold more than whitespace, a size, a minimum size or a
/// video mode's size must not be empty, and a set of allowed orientations
/// must hold one.
pub fn check_window_command_values(command: &WindowCommand) -> Result<(), WindowError> {
    match command {
        WindowCommand::SetTitle { title, .. } => check_title(title),
        WindowCommand::SetSize { width, height, .. }
        | WindowCommand::SetMinSize {
            size: Some([width, height]),
            ..
        }
        | WindowCommand::SetMaxSize {
            size: Some([width, height]),
            ..
        } => check_size(*width, *height),
        WindowCommand::SetVideoMode { mode, .. } => check_size(mode.width, mode.height),
        WindowCommand::SetAllowedOrientations { allowed, .. } if *allowed == ScreenOrientations::NONE => {
            Err(WindowError::EmptyOrientations)
        }
        _ => Ok(()),
    }
}

/// Check `command`, a write to one of `windows`: its values as
/// [`check_window_command_values`] does, then that the window exists, that
/// a cursor change other than a grab is one `capabilities` can make, and
/// that a monitor, a video mode or exclusive fullscreen is one `monitors`
/// lists for the window. A grab is not refused here: the platform falls back
/// from one it cannot make. Before a backend reports its monitors there is
/// nothing to refuse by, and the backend settles what was asked.
pub fn check_window_command(
    windows: &Windows,
    capabilities: PointerCapabilities,
    monitors: Option<&Monitors>,
    command: WindowCommand,
) -> Result<CheckedWindowCommand, WindowError> {
    check_window_command_values(&command)?;
    let id = command.id();
    let Some(state) = windows.get(id) else {
        return Err(WindowError::UnknownWindow(id));
    };
    check_monitor_command(monitors, state, &command)?;
    if let Some(operation) = command.pointer_operation()
        && !matches!(operation, PointerOperation::Grab(_))
    {
        capabilities.action(operation)?;
    }
    Ok(CheckedWindowCommand(command))
}

/// Record what `command` changes in `state`, the window's state as the game
/// reads it, so the rest of the frame reads the change. A cursor change, a
/// keep-screen-awake request and a set of allowed orientations are not
/// recorded: each holds once the platform applies it.
pub fn apply_window_command_state(state: &mut WindowState, command: &CheckedWindowCommand) {
    match &command.0 {
        WindowCommand::SetTitle { title, .. } => state.title.clone_from(title),
        WindowCommand::SetSize { width, height, .. } => {
            state.width = *width;
            state.height = *height;
            state.resized = true;
        }
        WindowCommand::SetMinSize { size, .. } => state.min_size = *size,
        WindowCommand::SetMaxSize { size, .. } => state.max_size = *size,
        WindowCommand::SetPosition { position, .. } => state.desktop_origin = Some(*position),
        WindowCommand::SetMaximized { maximized, .. } => state.maximized = *maximized,
        WindowCommand::SetFullscreen { .. } | WindowCommand::SetMonitor { .. } | WindowCommand::SetVideoMode { .. } => {
            record_monitor_command(state, &command.0);
        }
        WindowCommand::SetResizable { resizable, .. } => state.resizable = *resizable,
        WindowCommand::SetPresentMode { mode, .. } => state.present_mode = *mode,
        WindowCommand::SetTheme { theme, .. } => state.theme = *theme,
        WindowCommand::RequestClose { .. } => state.close_requested = true,
        _ => {}
    }
}

/// Queue `command` for the platform, which carries it out after the frame.
pub fn apply_window_command_queue(commands: &mut WindowCommands, command: CheckedWindowCommand) {
    commands.queue.push(command.0);
}

/// Check the values of `descriptor`, a window to open, which need no world
/// to judge: its title must hold more than whitespace and its size must not
/// be empty.
pub fn check_window_descriptor_values(descriptor: &WindowDescriptor) -> Result<(), WindowError> {
    check_title(&descriptor.title)?;
    check_size(descriptor.size.width, descriptor.size.height)
}

/// Check `descriptor`, a window to open: its values as
/// [`check_window_descriptor_values`] does, then that its cursor is one
/// `capabilities` can show.
pub fn check_create_window(
    capabilities: PointerCapabilities,
    descriptor: WindowDescriptor,
) -> Result<CheckedWindowDescriptor, WindowError> {
    check_window_descriptor_values(&descriptor)?;
    descriptor.validate_pointer(capabilities)?;
    Ok(CheckedWindowDescriptor(descriptor))
}

/// List the window `descriptor` describes in `windows`, under a new id.
pub fn apply_create_window_state(windows: &mut Windows, descriptor: &CheckedWindowDescriptor) -> WindowId {
    windows.create(&descriptor.0)
}

/// Queue the platform to open window `id`, which it does after the frame.
pub fn apply_create_window_queue(commands: &mut WindowCommands, id: WindowId, descriptor: CheckedWindowDescriptor) {
    commands.create_for(id, descriptor.0);
}

/// Check `command` and apply it to `world`: to the window's state, which for
/// the primary window is its own resource copied into the window list, and
/// then to the queue. A world without a window list or a queue refuses it.
pub fn write_window(world: &mut World, command: WindowCommand) -> Result<(), WindowError> {
    let capabilities = pointer_capabilities(world);
    let command = {
        let windows = world
            .get_resource::<Windows>()
            .ok_or(WindowError::MissingResource("Windows"))?;
        let monitors = world.get_resource::<Monitors>();
        check_window_command(&windows, capabilities, monitors.as_deref(), command)?
    };
    if world.get_resource::<WindowCommands>().is_none() {
        return Err(WindowError::MissingResource("WindowCommands"));
    }
    let id = command.id();
    let is_primary = id == world.resource::<Windows>().primary;
    let primary_state = if is_primary {
        world.get_resource_mut::<WindowState>().map(|mut state| {
            apply_window_command_state(&mut state, &command);
            state.clone()
        })
    } else {
        None
    };
    let mut windows = world.resource_mut::<Windows>();
    match primary_state {
        Some(state) => windows.sync_primary_state(&state),
        None => {
            if let Some(state) = windows.get_mut(id) {
                apply_window_command_state(state, &command);
            }
        }
    }
    apply_window_command_queue(&mut world.resource_mut::<WindowCommands>(), command);
    Ok(())
}

/// Check `descriptor` and open the window it describes in `world`: listed at
/// once, opened by the platform after the frame. A world without a window
/// list or a queue refuses it.
pub fn create_window(world: &mut World, descriptor: WindowDescriptor) -> Result<WindowId, WindowError> {
    let descriptor = check_create_window(pointer_capabilities(world), descriptor)?;
    if world.get_resource::<WindowCommands>().is_none() {
        return Err(WindowError::MissingResource("WindowCommands"));
    }
    let mut windows = world
        .get_resource_mut::<Windows>()
        .ok_or(WindowError::MissingResource("Windows"))?;
    let id = apply_create_window_state(&mut windows, &descriptor);
    apply_create_window_queue(&mut world.resource_mut::<WindowCommands>(), id, descriptor);
    Ok(id)
}

fn check_title(title: &str) -> Result<(), WindowError> {
    if title.trim().is_empty() {
        return Err(WindowError::EmptyTitle);
    }
    Ok(())
}

fn check_size(width: u32, height: u32) -> Result<(), WindowError> {
    if width == 0 || height == 0 {
        return Err(WindowError::EmptySize);
    }
    Ok(())
}

fn pointer_capabilities(world: &World) -> PointerCapabilities {
    world
        .get_resource::<PointerCapabilities>()
        .map(|capabilities| *capabilities)
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/writes.rs"]
mod tests;
