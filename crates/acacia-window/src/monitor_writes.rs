//! What a window may ask of the monitors: which one it is on, and exclusive
//! fullscreen in one of its video modes.
//!
//! A request is judged against the list the backend reported. Before any
//! report there is nothing to judge it against, so it is taken as asked: the
//! backend carries it out when it opens the window, falls back where the
//! monitor or the mode is gone, and writes what the platform did into the
//! window's state. That is how a game's saved choice, applied while the
//! startup world attaches, holds before the first frame.

use acacia_app::WindowMode;

use crate::{Monitors, VideoMode, WindowCommand, WindowError, WindowState};

/// Check what `command` asks of `monitors` for the window in `state`. A
/// monitor must be listed, and one the platform gives no position takes only
/// a fullscreen window; exclusive fullscreen needs the window's monitor to
/// list video modes, and a chosen mode to be one of them. Every other
/// command passes, and so does every command before a backend reports.
pub(crate) fn check_monitor_command(
    monitors: Option<&Monitors>,
    state: &WindowState,
    command: &WindowCommand,
) -> Result<(), WindowError> {
    let Some(monitors) = monitors.filter(|monitors| monitors.generation() > 0) else {
        return Ok(());
    };
    match command {
        WindowCommand::SetMonitor { name, .. } => {
            let monitor = monitors
                .find(name)
                .ok_or_else(|| WindowError::UnknownMonitor(name.clone()))?;
            if state.fullscreen == WindowMode::Windowed && monitor.position.is_none() {
                return Err(WindowError::UnknownMonitorPosition(name.clone()));
            }
            Ok(())
        }
        WindowCommand::SetVideoMode { mode, .. } => {
            if !video_modes(monitors, state)?.contains(mode) {
                return Err(WindowError::UnsupportedVideoMode(*mode));
            }
            Ok(())
        }
        WindowCommand::SetFullscreen {
            mode: WindowMode::Exclusive,
            ..
        } => video_modes(monitors, state).map(|_| ()),
        _ => Ok(()),
    }
}

/// The video modes of the monitor the window in `state` is on: the one its
/// state names, or where the platform has not said, its primary monitor or
/// else the first it lists. A monitor with none has no exclusive fullscreen.
fn video_modes<'a>(monitors: &'a Monitors, state: &WindowState) -> Result<&'a [VideoMode], WindowError> {
    state
        .monitor
        .as_deref()
        .and_then(|name| monitors.find(name))
        .or_else(|| monitors.primary())
        .or_else(|| monitors.list().first())
        .map(|monitor| monitor.video_modes.as_slice())
        .filter(|modes| !modes.is_empty())
        .ok_or(WindowError::UnsupportedExclusiveFullscreen)
}

/// Record in `state` what `command` asks of the window's mode and monitor,
/// so the rest of the frame reads it and a later request is judged against
/// it. The backend overwrites it with what the platform did.
pub(crate) fn record_monitor_command(state: &mut WindowState, command: &WindowCommand) {
    match command {
        WindowCommand::SetFullscreen { mode, .. } => {
            state.fullscreen = *mode;
            if *mode != WindowMode::Exclusive {
                state.video_mode = None;
            }
        }
        WindowCommand::SetMonitor { name, .. } => state.monitor = Some(name.clone()),
        WindowCommand::SetVideoMode { mode, .. } => {
            state.fullscreen = WindowMode::Exclusive;
            state.video_mode = Some(*mode);
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "tests/monitor_writes.rs"]
mod tests;
