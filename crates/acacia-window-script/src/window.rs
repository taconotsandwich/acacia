use acacia_app::{PresentMode, WindowMode};
use acacia_core::{CursorLockMode, TextureRef, Vector2, Vector2Int, WindowId};
use acacia_script_host::ctx::ScriptCtx;
use acacia_window::engine::{
    CheckedWindowCommand, apply_create_window_queue, apply_create_window_state, apply_set_window_icon,
    apply_window_command_queue, apply_window_command_state, check_create_window, check_set_window_icon,
    check_set_window_icon_values, check_window_command, read_dropped_files, read_window_state, window_ids,
};
use acacia_window::{
    Monitors, PointerCapabilities, WindowCommand, WindowCommands, WindowDescriptor, WindowError, WindowIcons,
    WindowInputFrames, WindowSize, WindowState, WindowTheme, Windows,
};

mod clipboard;
mod file_dialog;
mod monitor;
mod screen;

/// A window of the game, the twin of C# `Window`.
///
/// It is a handle to the window by id: each member reads or writes the window
/// through the script context. Reads see the window as the game does this
/// frame. A write is checked, shows in what the rest of the frame reads, and
/// reaches the platform after the frame, by the path the C ABI's writes take.
/// A handle can outlive its window: once the window is gone, reads return
/// `None` and writes [`WindowError::UnknownWindow`].
///
/// A script that declares its access declares `Windows` and `WindowState`
/// to read; to write, it declares them and `WindowCommands` to write and
/// `PointerCapabilities` to read. What asks something of a monitor, which is
/// [`Self::set_monitor`], [`Self::set_video_mode`] and [`Self::set_mode`] to
/// exclusive fullscreen, also declares `Monitors` to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Window {
    id: WindowId,
}

impl Window {
    /// The game's main window.
    pub const fn main() -> Self {
        Self { id: WindowId::PRIMARY }
    }

    /// Open a window as `descriptor` describes. The game lists it at once,
    /// and the platform opens it after the frame.
    pub fn create(ctx: &mut ScriptCtx<'_>, descriptor: &WindowDescriptor) -> Result<Self, WindowError> {
        let capabilities = pointer_capabilities(ctx);
        let descriptor = check_create_window(capabilities, descriptor.clone())?;
        if ctx.resource::<WindowCommands>().is_none() {
            return Err(WindowError::MissingResource("WindowCommands"));
        }
        let id = {
            let mut windows = ctx
                .resource_mut::<Windows>()
                .ok_or(WindowError::MissingResource("Windows"))?;
            apply_create_window_state(&mut windows, &descriptor)
        };
        let mut commands = ctx
            .resource_mut::<WindowCommands>()
            .ok_or(WindowError::MissingResource("WindowCommands"))?;
        apply_create_window_queue(&mut commands, id, descriptor);
        Ok(Self { id })
    }

    /// The window with `id`, or `None` when the game has no such window.
    pub fn try_get(ctx: &ScriptCtx<'_>, id: WindowId) -> Option<Self> {
        let window = Self { id };
        window.read(ctx, |_| ()).map(|()| window)
    }

    /// Every window the game has, in id order, so the main window first.
    pub fn all(ctx: &ScriptCtx<'_>) -> Vec<Self> {
        window_ids(ctx.resource::<Windows>().as_deref())
            .into_iter()
            .map(|id| Self { id })
            .collect()
    }

    /// The window's id, which stays the same for as long as it is open.
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// Whether this is the main window.
    pub fn is_primary(&self) -> bool {
        self.id == WindowId::PRIMARY
    }

    /// The title the operating system shows for the window.
    pub fn title(&self, ctx: &ScriptCtx<'_>) -> Option<String> {
        self.read(ctx, |state| state.title.clone())
    }

    /// Set the title, which must hold more than whitespace.
    pub fn set_title(&self, ctx: &mut ScriptCtx<'_>, title: &str) -> Result<(), WindowError> {
        self.write(
            ctx,
            WindowCommand::SetTitle {
                id: self.id,
                title: title.to_owned(),
            },
        )
    }

    /// The size of the window's client area in physical pixels.
    pub fn size(&self, ctx: &ScriptCtx<'_>) -> Option<WindowSize> {
        self.read(ctx, |state| WindowSize::new(state.width, state.height))
    }

    /// Resize the client area to `size` physical pixels, neither of them zero.
    pub fn set_size(&self, ctx: &mut ScriptCtx<'_>, size: WindowSize) -> Result<(), WindowError> {
        self.write(
            ctx,
            WindowCommand::SetSize {
                id: self.id,
                width: size.width,
                height: size.height,
            },
        )
    }

    /// The client area's width in physical pixels.
    pub fn width(&self, ctx: &ScriptCtx<'_>) -> Option<u32> {
        self.read(ctx, |state| state.width)
    }

    /// Resize the client area to `width` physical pixels, keeping its height.
    pub fn set_width(&self, ctx: &mut ScriptCtx<'_>, width: u32) -> Result<(), WindowError> {
        let height = self.height(ctx).ok_or(WindowError::UnknownWindow(self.id))?;
        self.set_size(ctx, WindowSize::new(width, height))
    }

    /// The client area's height in physical pixels.
    pub fn height(&self, ctx: &ScriptCtx<'_>) -> Option<u32> {
        self.read(ctx, |state| state.height)
    }

    /// Resize the client area to `height` physical pixels, keeping its width.
    pub fn set_height(&self, ctx: &mut ScriptCtx<'_>, height: u32) -> Result<(), WindowError> {
        let width = self.width(ctx).ok_or(WindowError::UnknownWindow(self.id))?;
        self.set_size(ctx, WindowSize::new(width, height))
    }

    /// The client area's size in logical points: its physical size divided by
    /// the scale factor, fractions kept.
    pub fn logical_size(&self, ctx: &ScriptCtx<'_>) -> Option<Vector2> {
        self.read(ctx, |state| {
            Vector2::new(
                (f64::from(state.width) / state.scale_factor) as f32,
                (f64::from(state.height) / state.scale_factor) as f32,
            )
        })
    }

    /// The client area's width divided by its height.
    pub fn aspect_ratio(&self, ctx: &ScriptCtx<'_>) -> Option<f32> {
        self.read(ctx, |state| state.width as f32 / state.height as f32)
    }

    /// How many physical pixels the platform lays out per logical point.
    pub fn scale_factor(&self, ctx: &ScriptCtx<'_>) -> Option<f64> {
        self.read(ctx, |state| state.scale_factor)
    }

    /// Whether the window has input focus.
    pub fn focused(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.focused)
    }

    /// Whether the window is minimized.
    pub fn minimized(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.minimized)
    }

    /// The paths of the files and folders dropped on the window this frame,
    /// in the order the platform reported them, or `None` when the window is
    /// gone.
    pub fn dropped_files(&self, ctx: &ScriptCtx<'_>) -> Option<Vec<String>> {
        read_dropped_files(
            ctx.resource::<Windows>().as_deref(),
            ctx.resource::<WindowState>().as_deref(),
            ctx.resource::<WindowInputFrames>().as_deref(),
            self.id,
        )
        .map(<[String]>::to_vec)
    }

    /// Whether the window is maximized, as the platform last reported it.
    pub fn maximized(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.maximized)
    }

    /// Maximize the window, or restore it. The platform says after the frame
    /// whether it did.
    pub fn set_maximized(&self, ctx: &mut ScriptCtx<'_>, maximized: bool) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetMaximized { id: self.id, maximized })
    }

    /// The smallest client area the user can resize the window to, in
    /// physical pixels, or `None` when it has no minimum or is gone.
    pub fn min_size(&self, ctx: &ScriptCtx<'_>) -> Option<WindowSize> {
        self.read(ctx, |state| {
            state.min_size.map(|[width, height]| WindowSize::new(width, height))
        })
        .flatten()
    }

    /// Keep the user from resizing the client area below `size` physical
    /// pixels, neither of them zero, or with `None` let them make it as
    /// small as the platform allows.
    pub fn set_min_size(&self, ctx: &mut ScriptCtx<'_>, size: Option<WindowSize>) -> Result<(), WindowError> {
        self.write(
            ctx,
            WindowCommand::SetMinSize {
                id: self.id,
                size: size.map(|size| [size.width, size.height]),
            },
        )
    }

    /// Where the window's client area sits on the desktop, its top-left
    /// corner in physical pixels, or `None` where the platform does not say,
    /// as on Wayland, the web and mobile, or when the window is gone.
    pub fn position(&self, ctx: &ScriptCtx<'_>) -> Option<Vector2Int> {
        self.read(ctx, |state| state.desktop_origin.map(Vector2Int::from_array))
            .flatten()
    }

    /// Move the window so its client area's top-left corner sits at
    /// `position` on the desktop, in physical pixels. A platform that keeps
    /// windows from placing themselves leaves it where it is.
    pub fn set_position(&self, ctx: &mut ScriptCtx<'_>, position: Vector2Int) -> Result<(), WindowError> {
        self.write(
            ctx,
            WindowCommand::SetPosition {
                id: self.id,
                position: position.to_array(),
            },
        )
    }

    /// Seconds an outstanding frame request has waited to be submitted for
    /// presentation, zero when none waits. This is not when the display shows
    /// the frame.
    pub fn presentation_wait_seconds(&self, ctx: &ScriptCtx<'_>) -> Option<f64> {
        self.read(ctx, |state| state.presentation_wait_seconds)
    }

    /// Whether a close has been asked of the window, by the user or by
    /// [`Self::request_close`].
    pub fn close_requested(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.close_requested)
    }

    /// Whether the window's size changed this frame.
    pub fn resized_this_frame(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.resized)
    }

    /// Whether the window is windowed or fills its monitor, and how.
    pub fn mode(&self, ctx: &ScriptCtx<'_>) -> Option<WindowMode> {
        self.read(ctx, |state| state.fullscreen)
    }

    /// Show the window windowed or filling its monitor. Exclusive fullscreen
    /// holds the monitor in the video mode [`Self::set_video_mode`] chose,
    /// or the one the monitor is in, and is refused with
    /// [`WindowError::UnsupportedExclusiveFullscreen`] where the window's
    /// monitor lists no video modes: Wayland, the web and the mobile
    /// platforms.
    pub fn set_mode(&self, ctx: &mut ScriptCtx<'_>, mode: WindowMode) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetFullscreen { id: self.id, mode })
    }

    /// Whether the user can resize the window.
    pub fn resizable(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.resizable)
    }

    /// Let the user resize the window, or stop them.
    pub fn set_resizable(&self, ctx: &mut ScriptCtx<'_>, resizable: bool) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetResizable { id: self.id, resizable })
    }

    /// The present mode asked of the window. A surface that lacks it presents
    /// in the next mode [`PresentMode`] lists for it, and this keeps
    /// reporting the mode asked for.
    pub fn present_mode(&self, ctx: &ScriptCtx<'_>) -> Option<PresentMode> {
        self.read(ctx, |state| state.present_mode)
    }

    /// Present the window's frames in `mode` from the next frame on.
    pub fn set_present_mode(&self, ctx: &mut ScriptCtx<'_>, mode: PresentMode) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetPresentMode { id: self.id, mode })
    }

    /// Whether the operating system's cursor shows over the window, as the
    /// platform last applied it. In the shape
    /// [`CursorIcon::Hidden`](acacia_window::CursorIcon::Hidden) it does
    /// not, whatever [`Self::set_cursor_visible`] asked.
    pub fn cursor_visible(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, WindowState::shows_cursor)
    }

    /// Show the cursor over the window in its shape, or hide it whatever its
    /// shape. It changes once the platform applies it, after the frame.
    pub fn set_cursor_visible(&self, ctx: &mut ScriptCtx<'_>, visible: bool) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetCursorVisible { id: self.id, visible })
    }

    /// How the window holds the cursor, as the platform last applied it.
    pub fn cursor_lock_mode(&self, ctx: &ScriptCtx<'_>) -> Option<CursorLockMode> {
        self.read(ctx, |state| state.cursor_grab)
    }

    /// Free, lock or confine the cursor. It changes once the platform applies
    /// it, after the frame; a platform that cannot lock confines instead.
    pub fn set_cursor_lock_mode(&self, ctx: &mut ScriptCtx<'_>, mode: CursorLockMode) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetCursorGrab { id: self.id, mode })
    }

    /// The window's theme: the one it was given, or under
    /// [`WindowTheme::System`] the one the platform shows, once it says.
    pub fn theme(&self, ctx: &ScriptCtx<'_>) -> Option<WindowTheme> {
        self.read(ctx, |state| state.theme)
    }

    /// Give the window's frame and system controls `theme`.
    pub fn set_theme(&self, ctx: &mut ScriptCtx<'_>, theme: WindowTheme) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetTheme { id: self.id, theme })
    }

    /// Ask the window to close. [`Self::close_requested`] reads true from
    /// now on.
    pub fn request_close(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::RequestClose { id: self.id })
    }

    /// Draw the user's eye to the window, as a flashing taskbar entry or a
    /// bouncing dock icon does, until it gains focus. A platform without
    /// such a signal ignores it.
    pub fn request_attention(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::RequestAttention { id: self.id })
    }

    /// Whether the platform is currently holding a keep-screen-awake request
    /// for this window. Reports what is actually applied, so it stays `false`
    /// on platforms that do not support keeping the screen awake.
    pub fn keep_screen_awake(&self, ctx: &ScriptCtx<'_>) -> Option<bool> {
        self.read(ctx, |state| state.keep_screen_awake)
    }

    /// Request that the platform keep the screen awake while this window is
    /// open, or release that request. Never fails because the platform lacks
    /// support: unsupported platforms log a warning once and leave
    /// [`Self::keep_screen_awake`] `false`. Released automatically when the
    /// window closes or the game exits.
    pub fn set_keep_screen_awake(&self, ctx: &mut ScriptCtx<'_>, keep_awake: bool) -> Result<(), WindowError> {
        self.write(
            ctx,
            WindowCommand::SetKeepScreenAwake {
                id: self.id,
                keep_awake,
            },
        )
    }

    /// Set the window's icon from a texture asset or runtime texture. Pass
    /// [`TextureRef::nil()`] to restore the platform default icon.
    ///
    /// The host resolves `icon` into RGBA8 pixels when the next frame starts.
    /// Render textures hold no CPU pixels and are refused with
    /// [`WindowError::UnsupportedWindowIcon`]; a game without
    /// `acacia-rendering` is refused with
    /// [`WindowError::RenderingUnavailable`]. Runtime window icons apply on
    /// Windows and Linux X11; macOS, Wayland, web, and mobile platforms ignore
    /// the request and log a warning once.
    pub fn set_icon(&self, ctx: &mut ScriptCtx<'_>, icon: TextureRef) -> Result<(), WindowError> {
        check_set_window_icon_values(icon)?;
        let resolver_installed = ctx
            .resource::<WindowIcons>()
            .as_deref()
            .is_some_and(WindowIcons::has_resolver);
        let checked = {
            let windows = ctx
                .resource::<Windows>()
                .ok_or(WindowError::MissingResource("Windows"))?;
            check_set_window_icon(&windows, resolver_installed, self.id, icon)?
        };
        apply_set_window_icon(
            ctx,
            checked,
            |ctx, apply| {
                let mut commands = ctx
                    .resource_mut::<WindowCommands>()
                    .ok_or(WindowError::MissingResource("WindowCommands"))?;
                apply(&mut commands);
                Ok(())
            },
            |ctx, apply| {
                if let Some(mut icons) = ctx.resource_mut::<WindowIcons>() {
                    apply(&mut icons);
                }
            },
        )
    }

    fn read<T>(&self, ctx: &ScriptCtx<'_>, read: impl FnOnce(&WindowState) -> T) -> Option<T> {
        read_window_state(
            ctx.resource::<Windows>().as_deref(),
            ctx.resource::<WindowState>().as_deref(),
            self.id,
            read,
        )
    }

    /// Check `command` and apply it, one resource at a time as the context
    /// lends them: to the window's state, which for the primary window is
    /// its own resource copied into the window list, and then to the queue.
    pub(crate) fn write(&self, ctx: &mut ScriptCtx<'_>, command: WindowCommand) -> Result<(), WindowError> {
        let capabilities = pointer_capabilities(ctx);
        let (command, primary) = {
            let windows = ctx
                .resource::<Windows>()
                .ok_or(WindowError::MissingResource("Windows"))?;
            let monitors = asks_monitors(&command).then(|| ctx.resource::<Monitors>()).flatten();
            let command = check_window_command(&windows, capabilities, monitors.as_deref(), command)?;
            (command, windows.primary)
        };
        if ctx.resource::<WindowCommands>().is_none() {
            return Err(WindowError::MissingResource("WindowCommands"));
        }
        if self.id == primary
            && let Some(state) = self.apply_to_primary_state(ctx, &command)
        {
            if let Some(mut windows) = ctx.resource_mut::<Windows>() {
                windows.sync_primary_state(&state);
            }
        } else if let Some(mut windows) = ctx.resource_mut::<Windows>()
            && let Some(state) = windows.get_mut(self.id)
        {
            apply_window_command_state(state, &command);
        }
        let mut commands = ctx
            .resource_mut::<WindowCommands>()
            .ok_or(WindowError::MissingResource("WindowCommands"))?;
        apply_window_command_queue(&mut commands, command);
        Ok(())
    }

    fn apply_to_primary_state(&self, ctx: &mut ScriptCtx<'_>, command: &CheckedWindowCommand) -> Option<WindowState> {
        let mut state = ctx.resource_mut::<WindowState>()?;
        apply_window_command_state(&mut state, command);
        Some(state.clone())
    }
}

/// Whether `command` asks something of a monitor, so that checking it reads
/// the monitors.
fn asks_monitors(command: &WindowCommand) -> bool {
    matches!(
        command,
        WindowCommand::SetMonitor { .. }
            | WindowCommand::SetVideoMode { .. }
            | WindowCommand::SetFullscreen {
                mode: WindowMode::Exclusive,
                ..
            }
    )
}

pub(crate) fn pointer_capabilities(ctx: &ScriptCtx<'_>) -> PointerCapabilities {
    ctx.resource::<PointerCapabilities>()
        .map(|capabilities| *capabilities)
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/window.rs"]
mod tests;
