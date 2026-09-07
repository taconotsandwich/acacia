//! What shape a frame of routing leaves the window's pointer in.
//!
//! A cursor is one answer per window rather than per canvas: the canvases on
//! the window are asked topmost first, the first one the pointer is bound to
//! answers, and the window is asked for the shape only when it differs from
//! the one it holds --
//! a window is told what to become, not told again every frame what it already
//! is. Text input is the window's other per-frame answer and belongs to the
//! field that has focus, so `text_edit::sync_window_text_input` states it.

use acacia_ui_style::Cursor;
use acacia_window::{WindowCommands, WindowCursorIcon, WindowState, Windows};

use super::*;

/// The shape the pointer takes over `node`.
///
/// `cursor` inherits, so the element the pointer is on already carries the
/// answer its ancestors gave it and nothing walks the tree again. `auto` is a
/// preference not stated rather than a shape, so it reads as the platform's
/// own pointer -- the same thing `default` names deliberately.
pub(super) fn cursor_icon(state: &MountedUiInstance, node: u32) -> WindowCursorIcon {
    match state.style(node).cursor {
        Cursor::Auto
            if controls::split::is_split(state.view(), node)
                && !is_within_disabled_control(state.view(), node) =>
        {
            if controls::split::axis(state.view(), node) == 0 {
                WindowCursorIcon::ColResize
            } else {
                WindowCursorIcon::RowResize
            }
        }
        Cursor::Auto | Cursor::Default => WindowCursorIcon::Default,
        Cursor::Pointer => WindowCursorIcon::Pointer,
        Cursor::Text => WindowCursorIcon::Text,
        Cursor::Crosshair => WindowCursorIcon::Crosshair,
        Cursor::Move => WindowCursorIcon::Move,
        Cursor::Grab => WindowCursorIcon::Grab,
        Cursor::Grabbing => WindowCursorIcon::Grabbing,
        Cursor::NotAllowed => WindowCursorIcon::NotAllowed,
        Cursor::Wait => WindowCursorIcon::Wait,
        Cursor::Progress => WindowCursorIcon::Progress,
        Cursor::Help => WindowCursorIcon::Help,
        Cursor::EwResize => WindowCursorIcon::EwResize,
        Cursor::NsResize => WindowCursorIcon::NsResize,
        Cursor::NeswResize => WindowCursorIcon::NeswResize,
        Cursor::NwseResize => WindowCursorIcon::NwseResize,
        Cursor::ColResize => WindowCursorIcon::ColResize,
        Cursor::RowResize => WindowCursorIcon::RowResize,
        Cursor::CursorNone => WindowCursorIcon::Hidden,
    }
}

/// Ask `window` for `cursor`, and only when that is news.
pub(super) fn sync_window_cursor(world: &mut World, window: WindowId, cursor: WindowCursorIcon) {
    if current_cursor(world, window).unwrap_or_default() == cursor {
        return;
    }
    if let Some(commands) = world.get_resource_mut::<WindowCommands>() {
        commands.set_cursor_icon_for(window, cursor);
    }
}

/// The shape `window`'s pointer holds right now. `None` when the world knows of
/// no such window, which is every headless test that never built one.
fn current_cursor(world: &World, window: WindowId) -> Option<WindowCursorIcon> {
    let windows = world.get_resource::<Windows>();
    let known = windows
        .as_deref()
        .and_then(|windows| windows.get(window))
        .map(|state| state.cursor_icon);
    drop(windows);
    if known.is_some() {
        return known;
    }
    let state = world.get_resource::<WindowState>();
    let fallback = state
        .as_deref()
        .filter(|state| state.id == window)
        .map(|state| state.cursor_icon);
    drop(state);
    fallback
}
