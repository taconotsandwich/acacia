#[cfg(feature = "input")]
use acacia_core::Vector2;
use acacia_core::{TextureRef, WindowId};
#[cfg(feature = "input")]
use acacia_input::engine::{
    apply_set_cursor, apply_set_cursor_icon, check_set_cursor, check_set_cursor_icon, clear_cursor_request,
    withdraw_cursor_picture,
};
#[cfg(feature = "input")]
use acacia_input::{CursorState, Input};
use acacia_script_host::ctx::ScriptCtx;
use acacia_window::{CursorIcon, CursorMode, WindowCommand, WindowError};

use crate::Window;

/// The game's mouse cursor, the twin of the C# class `Cursor`.
///
/// A script that declares its access declares `Input` and `CursorState` to
/// write and `PointerCapabilities` to read. For a game without the input
/// package it declares what a write to [`Window`] does.
pub struct Cursor;

impl Cursor {
    /// Set a custom cursor picture over the main window from a texture asset or
    /// runtime texture. Pass [`TextureRef::nil()`] to restore the platform's
    /// default cursor at once.
    ///
    /// The host resolves `texture` into a cursor picture when the next frame
    /// starts, before the input system weighs window cursors: an imported
    /// texture asset loads and stays resident while the slot holds it, and a
    /// runtime texture's pixels are read when the next frame starts. A runtime
    /// texture must therefore stay alive until the next frame starts
    /// (destroying it first falls back to the default cursor with a warning);
    /// edits made before the next frame starts reach the cursor, while edits
    /// made after it has resolved do not. A picture and a shape from
    /// [`Self::set_icon`] replace each other, with the last call winning.
    ///
    /// Render textures hold no CPU pixels and are refused with
    /// [`WindowError::NoCpuPixels`]; [`CursorMode::ForceSoftware`] is refused
    /// with [`WindowError::UnsupportedSoftwareCursor`]; a pointer that shows
    /// no pictures is [`WindowError::UnsupportedPointer`]; a game without
    /// `acacia-rendering` is refused with [`WindowError::RenderingUnavailable`],
    /// and one without the input package, which places the picture, with
    /// [`WindowError::MissingResource`].
    pub fn set_cursor(
        ctx: &mut ScriptCtx<'_>,
        texture: TextureRef,
        hotspot: Vector2,
        mode: CursorMode,
    ) -> Result<(), WindowError> {
        #[cfg(feature = "input")]
        return Self::place_picture(ctx, texture, hotspot, mode);
        #[cfg(not(feature = "input"))]
        {
            let _ = (ctx, texture, hotspot, mode);
            Err(WindowError::MissingResource("CursorState"))
        }
    }

    #[cfg(feature = "input")]
    fn place_picture(
        ctx: &mut ScriptCtx<'_>,
        texture: TextureRef,
        hotspot: Vector2,
        mode: CursorMode,
    ) -> Result<(), WindowError> {
        let capabilities = crate::window::pointer_capabilities(ctx);
        let resolver_installed = ctx
            .resource::<CursorState>()
            .as_deref()
            .is_none_or(CursorState::has_picture_resolver);
        let checked = check_set_cursor(capabilities, resolver_installed, texture, hotspot.to_array(), mode)?;
        let is_clear = checked.is_clear();
        {
            let mut cursor = ctx
                .resource_mut::<CursorState>()
                .ok_or(WindowError::MissingResource("CursorState"))?;
            apply_set_cursor(&mut cursor, WindowId::PRIMARY.value(), checked);
        }
        if is_clear && let Some(mut input) = ctx.resource_mut::<Input>() {
            clear_cursor_request(&mut input, WindowId::PRIMARY.value());
        }
        Ok(())
    }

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
            Err(error) => return Some(Err(error.into())),
        };
        {
            let mut input = ctx.resource_mut::<Input>()?;
            apply_set_cursor_icon(&mut input, WindowId::PRIMARY.value(), checked);
        }
        if ctx
            .resource::<CursorState>()
            .is_some_and(|cursor| !cursor.texture.is_nil() || cursor.is_picture_pending())
            && let Some(mut cursor) = ctx.resource_mut::<CursorState>()
        {
            withdraw_cursor_picture(&mut cursor, WindowId::PRIMARY.value());
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
#[path = "tests/cursor.rs"]
mod tests;
