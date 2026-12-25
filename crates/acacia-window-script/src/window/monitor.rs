//! Which monitor a window is on and the video mode it holds in exclusive
//! fullscreen.

use acacia_script_host::ctx::ScriptCtx;
use acacia_window::{VideoMode, WindowCommand, WindowError};

use super::Window;

impl Window {
    /// The name [`Monitors`](acacia_window::Monitors) lists the window's
    /// monitor under, or `None` where the platform does not say, has not
    /// said yet, or the window is gone.
    pub fn monitor(&self, ctx: &ScriptCtx<'_>) -> Option<String> {
        self.read(ctx, |state| state.monitor.clone()).flatten()
    }

    /// Move the window to the monitor listed as `name`: a fullscreen window
    /// covers it, any other is centred on it.
    ///
    /// Refused with [`WindowError::UnknownMonitor`] when the list has no such
    /// monitor, and with [`WindowError::UnknownMonitorPosition`] for a window
    /// that is not fullscreen where the platform does not say where its
    /// monitors are, as on Wayland. Before the window backend has reported
    /// its monitors, which on a player is while the startup world's scripts
    /// attach, there is no list to refuse by: the request is kept for the
    /// backend, which leaves the window where the platform put it when the
    /// monitor is gone or the platform places the window itself.
    /// [`Self::monitor`] then reads where the window is.
    pub fn set_monitor(&self, ctx: &mut ScriptCtx<'_>, name: &str) -> Result<(), WindowError> {
        self.write(
            ctx,
            WindowCommand::SetMonitor {
                id: self.id,
                name: name.to_string(),
            },
        )
    }

    /// The video mode the window holds its monitor in, or `None` when it is
    /// not in exclusive fullscreen or the window is gone.
    pub fn video_mode(&self, ctx: &ScriptCtx<'_>) -> Option<VideoMode> {
        self.read(ctx, |state| state.video_mode).flatten()
    }

    /// Put the window in exclusive fullscreen, holding its monitor in `mode`.
    /// [`Self::set_mode`] to another mode gives the monitor back.
    ///
    /// Refused with [`WindowError::UnsupportedVideoMode`] when the window's
    /// monitor does not list `mode`, and with
    /// [`WindowError::UnsupportedExclusiveFullscreen`] where it lists none:
    /// Wayland, the web and the mobile platforms. Before the window backend
    /// has reported its monitors the request is kept for the backend, which
    /// takes the monitor's own mode when `mode` is gone and borderless
    /// fullscreen where there is no exclusive. [`Self::mode`] and
    /// [`Self::video_mode`] then read what the window got.
    pub fn set_video_mode(&self, ctx: &mut ScriptCtx<'_>, mode: VideoMode) -> Result<(), WindowError> {
        self.write(ctx, WindowCommand::SetVideoMode { id: self.id, mode })
    }
}

#[cfg(test)]
#[path = "../tests/window_monitor.rs"]
mod tests;
