//! Adapting retained per-window input facts into gameplay input.
//!
//! `acacia-window` owns the per-window pointer, keyboard, and text frame;
//! `acacia-input` owns logical actions over raw device controls. This is the one
//! seam between them: the primary window's frame is replayed as the raw control
//! and text events the input plugin already understands, so gameplay and UI read
//! the same backend facts instead of each keeping its own copy of the platform
//! stream.
//!
//! It also decides what the platform is told about a window's text capture,
//! which is a pure function of that window's focus, its standing text-input
//! request, and the candidate rectangle it last asked for, and when in a frame
//! the platform is told it.

use acacia_app::CursorLockMode;
use acacia_input_core::control_path::DeviceId;
use acacia_input_core::provider::QueuedInputEvent;
use acacia_input_core::raw::TextInputEvent;
use acacia_input_core::types::ActionValue;
use acacia_window::{
    WindowCandidateArea, WindowEvent, WindowEventKind, WindowInputFrame, WindowPointerId,
    WindowTextEvent, Windows,
};
use std::borrow::Cow;

pub(crate) fn mouse_button(button: winit::event::MouseButton) -> acacia_window::WindowMouseButton {
    use acacia_window::WindowMouseButton;
    match button {
        winit::event::MouseButton::Left => WindowMouseButton::Left,
        winit::event::MouseButton::Right => WindowMouseButton::Right,
        winit::event::MouseButton::Middle => WindowMouseButton::Middle,
        winit::event::MouseButton::Back => WindowMouseButton::Back,
        winit::event::MouseButton::Forward => WindowMouseButton::Forward,
        _ => WindowMouseButton::Other,
    }
}

pub(crate) fn adapt_device_motion(
    event: &winit::event::DeviceEvent,
    focused: bool,
) -> Option<QueuedInputEvent> {
    let winit::event::DeviceEvent::MouseMotion { delta: (x, y) } = event else {
        return None;
    };
    focused.then(|| QueuedInputEvent {
        device_id: DeviceId(1),
        control_path: "Mouse/Delta".into(),
        value: ActionValue::Vector2([*x as f32, *y as f32]),
    })
}

/// Raw mouse motion as an event of the window it belongs to: the focused one,
/// while it holds its cursor. Motion has no window of its own, and a free
/// cursor reports its movement as positions, so no other window takes it.
pub(crate) fn motion_window_event(
    event: &winit::event::DeviceEvent,
    windows: &Windows,
) -> Option<WindowEvent> {
    let winit::event::DeviceEvent::MouseMotion { delta: (x, y) } = event else {
        return None;
    };
    let window = windows
        .states
        .values()
        .find(|state| state.focused && state.cursor_grab != CursorLockMode::None)?;
    Some(WindowEvent {
        id: window.id,
        kind: WindowEventKind::MouseMotion {
            delta_x: *x as f32,
            delta_y: *y as f32,
        },
    })
}

/// Replay one window frame as gameplay raw input.
///
/// The mouse cursor reports its position once per frame, its button edges in
/// the order the platform reported them (so a press and release inside one
/// frame stays a press and a release), and the wheel movement accumulated over
/// the whole frame. Key edges follow, carrying the backend's own control path.
pub(crate) fn adapt_gameplay_input(
    frame: &WindowInputFrame,
    mut emit: impl FnMut(QueuedInputEvent),
) {
    let mut raw = |control_path: Cow<'static, str>, value: ActionValue| {
        emit(QueuedInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        });
    };

    if let Some(pointer) = frame.pointer(WindowPointerId::MOUSE) {
        if pointer.moved() {
            raw(
                "Mouse/Position".into(),
                ActionValue::Vector2(pointer.position()),
            );
        }
        for edge in pointer.transitions() {
            if let Some(name) = edge.button.control_name() {
                raw(
                    format!("Mouse/{name}").into(),
                    ActionValue::Bool(edge.pressed),
                );
            }
        }
        let wheel = pointer.wheel();
        if wheel != [0.0, 0.0] {
            raw("Mouse/ScrollDelta".into(), ActionValue::Vector2(wheel));
        }
    }

    for edge in frame.key_transitions() {
        raw(
            edge.control_path.clone().into(),
            ActionValue::Bool(edge.pressed),
        );
    }
}

/// Replay one window frame's text facts as gameplay text input, in the order
/// the platform reported them, so a commit that ends a composition stays after
/// the preedit it replaces. A window that asked for no text input
/// (`text_input_enabled` false) gives gameplay no committed text, although its
/// frame keeps it for the UI.
pub(crate) fn adapt_gameplay_text(
    frame: &WindowInputFrame,
    text_input_enabled: bool,
    mut emit: impl FnMut(TextInputEvent),
) {
    for event in frame.text_events() {
        if !text_input_enabled && matches!(event, WindowTextEvent::Committed(_)) {
            continue;
        }
        emit(match event {
            WindowTextEvent::CompositionStarted => TextInputEvent::CompositionEnabled,
            WindowTextEvent::CompositionUpdated { text, selection } => TextInputEvent::Preedit {
                text: text.clone(),
                selection: *selection,
            },
            WindowTextEvent::Committed(text) => TextInputEvent::Commit(text.clone()),
            WindowTextEvent::CompositionEnded => TextInputEvent::CompositionDisabled,
        });
    }
}

/// What the platform is told about one window's text capture.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct WindowTextCapture {
    pub(crate) ime_allowed: bool,
    pub(crate) candidate_area: Option<WindowCandidateArea>,
}

/// Resolve one window's text capture.
///
/// Only the focused window captures text: the platform hands the input method
/// to whichever window holds focus, and a candidate window left standing over a
/// blurred window would track a caret nobody is typing at. A window that asked
/// for no text input captures nothing either, candidate rectangle or not.
pub(crate) fn text_capture_for(
    focused: bool,
    text_input_enabled: bool,
    candidate_area: Option<WindowCandidateArea>,
) -> WindowTextCapture {
    if !focused || !text_input_enabled {
        return WindowTextCapture::default();
    }
    WindowTextCapture {
        ime_allowed: true,
        candidate_area,
    }
}

/// The steps of a redraw once its input is in, which a backend carries out on
/// its own windows. [`run_frame_steps`] holds the order.
pub(crate) trait FrameSteps {
    /// What the windows were drawn into, until it is presented.
    type Drawn;
    /// Runs the frame's update. False stops the frame.
    fn update(&mut self) -> bool;
    /// Draws the frame into the windows that have render work.
    fn draw(&mut self) -> Self::Drawn;
    /// Presents what was drawn. False stops the frame.
    fn present(&mut self, drawn: Self::Drawn) -> bool;
    /// Carries out what the frame asked of its windows: the window commands
    /// it queued, the native menus, and the cursor.
    fn apply_window_work(&mut self);
}

/// Run one redraw's steps. False when a step stopped the frame.
///
/// What the update asked of the windows is carried out in the frame that
/// asked, once it is presented: a field the frame focused has the platform
/// capturing text without waiting for a frame of its own, and a size or
/// fullscreen change never lands between the layout and the render that
/// read the old one.
pub(crate) fn run_frame_steps(steps: &mut impl FrameSteps, updates: bool) -> bool {
    if updates && !steps.update() {
        return false;
    }
    let drawn = steps.draw();
    if !steps.present(drawn) {
        return false;
    }
    steps.apply_window_work();
    true
}

#[cfg(test)]
#[path = "tests/window_input/mod.rs"]
mod tests;
