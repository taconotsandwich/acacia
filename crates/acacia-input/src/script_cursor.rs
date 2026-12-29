//! The cursor shape and picture a script asks for, checked and then placed
//! into `CursorState` and among the requests a window's cursor is resolved
//! from, so the C ABI and the Rust script API take one path.

use acacia_core::{TextureKind, TextureRef};
use acacia_input_core::cursor::{CursorIcon, CursorMode, CursorRequest, CursorState};
use acacia_input_core::pointer::{PointerCapabilities, PointerOperation, UnsupportedPointerOperation};

use crate::Input;

/// Why setting a custom cursor picture was refused.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CursorError {
    #[error("cursor hotspot coordinates must be finite")]
    NonFiniteHotspot,
    #[error("the engine has no software cursor; use CursorMode::Auto")]
    SoftwareCursorUnsupported,
    #[error("a {0:?} texture holds no CPU pixels and cannot be a cursor")]
    NoCpuPixels(TextureKind),
    #[error("this window backend does not support custom cursor images")]
    CustomImagesUnsupported,
    #[error("setting a cursor picture needs the {0} resource")]
    MissingResource(&'static str),
}

/// A cursor picture request that [`check_set_cursor`] accepted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheckedCursorPicture {
    texture: TextureRef,
    hotspot: [f32; 2],
    mode: CursorMode,
}

impl CheckedCursorPicture {
    pub fn texture(&self) -> TextureRef {
        self.texture
    }

    pub fn hotspot(&self) -> [f32; 2] {
        self.hotspot
    }

    pub fn mode(&self) -> CursorMode {
        self.mode
    }

    /// Whether this request clears the custom cursor picture back to the OS cursor.
    pub fn is_clear(&self) -> bool {
        self.texture.is_nil()
    }
}

/// Pure value checks for a custom cursor picture request: rejects non-finite
/// hotspots, [`CursorMode::ForceSoftware`], and render texture kinds that hold
/// no CPU pixels.
pub fn check_set_cursor_values(texture: TextureRef, hotspot: [f32; 2], mode: CursorMode) -> Result<(), CursorError> {
    if !hotspot[0].is_finite() || !hotspot[1].is_finite() {
        return Err(CursorError::NonFiniteHotspot);
    }
    if mode == CursorMode::ForceSoftware {
        return Err(CursorError::SoftwareCursorUnsupported);
    }
    if let Some(kind @ (TextureKind::Render | TextureKind::RenderAsset)) = texture.kind() {
        return Err(CursorError::NoCpuPixels(kind));
    }
    Ok(())
}

/// Check a custom cursor picture request against its values and `capabilities`.
///
/// The nil reference restores the OS cursor, so a pointer that draws no
/// pictures still accepts it.
pub fn check_set_cursor(
    capabilities: PointerCapabilities,
    texture: TextureRef,
    hotspot: [f32; 2],
    mode: CursorMode,
) -> Result<CheckedCursorPicture, CursorError> {
    check_set_cursor_values(texture, hotspot, mode)?;
    capabilities
        .action(PointerOperation::CustomImage {
            reset: texture.is_nil(),
        })
        .map_err(|_| CursorError::CustomImagesUnsupported)?;
    Ok(CheckedCursorPicture { texture, hotspot, mode })
}

/// Write `checked` to `cursor`, and when it is the nil reference clear the
/// script's cursor request on `input` and reset `window`'s appearance at once.
pub fn apply_set_cursor(
    cursor: &mut CursorState,
    input: Option<&mut Input>,
    window: u64,
    checked: CheckedCursorPicture,
) {
    apply_set_cursor_state(cursor, window, checked);
    if checked.is_clear()
        && let Some(input) = input
    {
        apply_clear_cursor_request(input, window);
    }
}

/// The [`CursorState`] half of [`apply_set_cursor`], for callers that borrow
/// one resource at a time.
pub fn apply_set_cursor_state(cursor: &mut CursorState, window: u64, checked: CheckedCursorPicture) {
    cursor.set_custom_for_window(
        window,
        checked.texture,
        checked.hotspot[0],
        checked.hotspot[1],
        checked.mode,
    );
    if checked.is_clear() {
        cursor.reset_window_appearance(window);
    }
}

/// Clear the script's standing cursor request on `input` for `window`.
pub fn apply_clear_cursor_request(input: &mut Input, window: u64) {
    input.state.set_script_cursor_request(window, None);
}

/// A cursor shape that [`check_set_cursor_icon`] accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckedCursorIcon(CursorIcon);

/// Check that a pointer with `capabilities` can take the shape `icon`. The
/// default shape is the one a pointer shows unasked, so no pointer refuses
/// it; hiding the pointer needs a platform that hides one, and any other
/// shape one that draws shapes.
pub fn check_set_cursor_icon(
    capabilities: PointerCapabilities,
    icon: CursorIcon,
) -> Result<CheckedCursorIcon, UnsupportedPointerOperation> {
    capabilities.action(PointerOperation::for_icon(icon))?;
    Ok(CheckedCursorIcon(icon))
}

/// Make `icon` what the script asks of `window`'s pointer, in place of the
/// shape or picture it asked for before. Withdraws any unresolved or active
/// picture on `cursor` for `window` so the shape wins. The request stands
/// until the script changes it, and is weighed with the window's others each
/// time cursors resolve: an element of the UI that owns the pointer outranks
/// it. The default shape is no request at all, which gives the pointer back.
pub fn apply_set_cursor_icon(
    input: &mut Input,
    cursor: Option<&mut CursorState>,
    window: u64,
    icon: CheckedCursorIcon,
) {
    apply_set_cursor_icon_input(input, window, icon);
    if let Some(cursor) = cursor {
        apply_set_cursor_icon_state(cursor, window);
    }
}

/// The [`Input`] half of [`apply_set_cursor_icon`], for callers that borrow
/// one resource at a time.
pub fn apply_set_cursor_icon_input(input: &mut Input, window: u64, icon: CheckedCursorIcon) {
    let request = (icon.0 != CursorIcon::Default).then_some(CursorRequest::Icon(icon.0));
    input.state.set_script_cursor_request(window, request);
}

/// The [`CursorState`] half of [`apply_set_cursor_icon`], withdrawing any
/// pending or active custom picture on `window`.
pub fn apply_set_cursor_icon_state(cursor: &mut CursorState, window: u64) {
    cursor.withdraw_picture(window);
}

#[cfg(test)]
#[path = "tests/script_cursor.rs"]
mod tests;
