//! The cursor shape a script asks for, checked and then placed among the
//! requests a window's cursor is resolved from, so the C ABI and the Rust
//! script API take one path.

use acacia_input_core::cursor::{CursorIcon, CursorRequest};
use acacia_input_core::pointer::{PointerCapabilities, PointerOperation, UnsupportedPointerOperation};

use crate::Input;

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
/// shape or picture it asked for before. The request stands until the script
/// changes it, and is weighed with the window's others each time cursors
/// resolve: an element of the UI that owns the pointer outranks it. The
/// default shape is no request at all, which gives the pointer back.
pub fn apply_set_cursor_icon(input: &mut Input, window: u64, icon: CheckedCursorIcon) {
    let request = (icon.0 != CursorIcon::Default).then_some(CursorRequest::Icon(icon.0));
    input.state.set_script_cursor_request(window, request);
}

#[cfg(test)]
#[path = "tests/script_cursor.rs"]
mod tests;
