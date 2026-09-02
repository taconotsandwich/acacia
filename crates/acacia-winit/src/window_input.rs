//! Adapting retained per-window input facts into gameplay input.
//!
//! `acacia-window` owns the per-window pointer/keyboard frame; `acacia-input`
//! owns logical actions over raw device controls. This is the one seam between
//! them: the primary window's frame is replayed as the raw control events the
//! input plugin already understands, so gameplay and UI read the same backend
//! facts instead of each keeping its own copy of the platform stream.

use acacia_input_core::control_path::DeviceId;
use acacia_input_core::provider::RawInputEvent;
use acacia_input_core::types::ActionValue;
use acacia_window::{WindowInputFrame, WindowMouseButton, WindowPointerId};

/// Raw control name for a pointer button, matching the mouse device published
/// by [`crate::event_loop::WinitInputProvider`]. Buttons outside that set have
/// no gameplay control and are dropped.
fn mouse_button_control(button: WindowMouseButton) -> Option<&'static str> {
    match button {
        WindowMouseButton::Left => Some("LeftButton"),
        WindowMouseButton::Right => Some("RightButton"),
        WindowMouseButton::Middle => Some("MiddleButton"),
        WindowMouseButton::Other => None,
    }
}

/// Replay one window frame as gameplay raw input.
///
/// The mouse cursor reports its position once per frame, its button edges in
/// the order the platform reported them (so a press and release inside one
/// frame stays a press and a release), and the wheel movement accumulated over
/// the whole frame. Key edges follow, carrying the backend's own control path.
pub(crate) fn adapt_gameplay_input(frame: &WindowInputFrame, mut emit: impl FnMut(RawInputEvent)) {
    let mut raw = |control_path: String, value: ActionValue| {
        emit(RawInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        });
    };

    if let Some(pointer) = frame.pointer(WindowPointerId::MOUSE) {
        if pointer.moved() {
            raw(
                "Mouse/Position".to_string(),
                ActionValue::Vector2(pointer.position()),
            );
        }
        for edge in pointer.transitions() {
            if let Some(name) = mouse_button_control(edge.button) {
                raw(format!("Mouse/{name}"), ActionValue::Bool(edge.pressed));
            }
        }
        let wheel = pointer.wheel();
        if wheel != [0.0, 0.0] {
            raw("Mouse/ScrollDelta".to_string(), ActionValue::Vector2(wheel));
        }
    }

    for edge in frame.key_transitions() {
        raw(edge.control_path.clone(), ActionValue::Bool(edge.pressed));
    }
}

#[cfg(test)]
#[path = "tests/window_input/mod.rs"]
mod tests;
