#[cfg(feature = "input")]
use acacia_input::engine::{apply_set_cursor_icon_input, apply_set_cursor_icon_state, check_set_cursor_icon};
#[cfg(feature = "input")]
use acacia_input::{CursorState, Input};
use acacia_script_host::ctx::ScriptCtx;
use acacia_window::{CursorIcon, WindowCommand, WindowError, WindowId};

use crate::Window;

/// The game's mouse cursor, the twin of the C# class `Cursor`.
///
/// A script that declares its access declares `Input` to write and
/// `PointerCapabilities` to read. For a game without the input package it
/// declares what a write to [`Window`] does.
pub struct Cursor;

impl Cursor {
    /// Set the shape of the main window's pointer.
    ///
    /// The shape is the script's standing request, in place of the one it
    /// asked for before. The input system weighs it with the window's other
    /// requests, later in the frame or at the start of the next: an element
    /// of the UI that owns the pointer outranks it, and it shows again once
    /// none does. [`CursorIcon::Default`] withdraws the request, which gives
    /// the pointer back.
    ///
    /// The pointer shows while [`Window::set_cursor_visible`] last asked for
    /// it and its shape is not [`CursorIcon::Hidden`], so
    /// [`Window::cursor_visible`] reads false under that shape until another
    /// one takes its place.
    ///
    /// A game without the input system has nothing to weigh the shape
    /// against, so the main window takes it after the frame.
    ///
    /// A shape the platform's pointer cannot take is
    /// [`WindowError::UnsupportedPointer`], and the request before it stands.
    /// No pointer refuses the default shape.
    pub fn set_icon(ctx: &mut ScriptCtx<'_>, icon: CursorIcon) -> Result<(), WindowError> {
        #[cfg(feature = "input")]
        if let Some(result) = Self::ask_input(ctx, icon) {
            return result;
        }
        Window::main().write(
            ctx,
            WindowCommand::SetCursorIcon {
                id: WindowId::PRIMARY,
                icon,
            },
        )
    }

    /// Check `icon` and make it the script's request for the main window's
    /// pointer, or return `None` in a world without the input system.
    #[cfg(feature = "input")]
    fn ask_input(ctx: &mut ScriptCtx<'_>, icon: CursorIcon) -> Option<Result<(), WindowError>> {
        let _ = ctx.resource::<Input>()?;
        let capabilities = crate::window::pointer_capabilities(ctx);
        let checked = match check_set_cursor_icon(capabilities, icon) {
            Ok(checked) => checked,
            Err(error) => return Some(Err(WindowError::UnsupportedPointer(error.to_string()))),
        };
        {
            let mut input = ctx.resource_mut::<Input>()?;
            apply_set_cursor_icon_input(&mut input, WindowId::PRIMARY.0, checked);
        }
        if ctx
            .resource::<CursorState>()
            .is_some_and(|cursor| !cursor.texture.is_nil() || cursor.is_picture_pending())
            && let Some(mut cursor) = ctx.resource_mut::<CursorState>()
        {
            apply_set_cursor_icon_state(&mut cursor, WindowId::PRIMARY.0);
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
#[path = "tests/cursor.rs"]
mod tests;
