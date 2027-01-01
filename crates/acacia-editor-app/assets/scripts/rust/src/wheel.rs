//! The wheel as the editor's own panels read it.

use acacia_core::WindowId;
use acacia_window::{WindowInputFrame, Windows};

/// How far the wheel carries content in `window` this frame, in logical
/// pixels, signed the way the platform reports it: positive carries content
/// right and down, which is what a line up does.
pub fn travel(frame: &WindowInputFrame, windows: Option<&Windows>, window: WindowId) -> [f32; 2] {
    let scale = windows
        .and_then(|windows| windows.get(window))
        .map_or(1.0, |state| state.scale_factor as f32);
    frame.wheel_travel(scale)
}
