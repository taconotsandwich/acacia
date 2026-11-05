use super::*;
use crate::{
    PRIMARY_WINDOW_ID, WindowClipboardOutcome, WindowEvent, WindowEventKind, WindowId,
    WindowMouseButton,
};

mod leave_and_wheel;
mod text_and_clipboard;

const SECONDARY: WindowId = WindowId(1);
const TOUCH: WindowPointerId = WindowPointerId(7);

fn moved(id: WindowId, x: f32, y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerMoved {
            pointer: WindowPointerId::MOUSE,
            kind: WindowPointerKind::Mouse,
            x,
            y,
            pressure: None,
        },
    }
}

fn touch_moved(
    id: WindowId,
    pointer: WindowPointerId,
    x: f32,
    y: f32,
    pressure: f32,
) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerMoved {
            pointer,
            kind: WindowPointerKind::Touch,
            x,
            y,
            pressure: Some(pressure),
        },
    }
}

fn touch_button(id: WindowId, pointer: WindowPointerId, pressed: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerButton {
            pointer,
            kind: WindowPointerKind::Touch,
            button: WindowMouseButton::Left,
            pressed,
        },
    }
}

fn button(id: WindowId, button: WindowMouseButton, pressed: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerButton {
            pointer: WindowPointerId::MOUSE,
            kind: WindowPointerKind::Mouse,
            button,
            pressed,
        },
    }
}

fn wheel(id: WindowId, delta_x: f32, delta_y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerWheel {
            pointer: WindowPointerId::MOUSE,
            kind: WindowPointerKind::Mouse,
            unit: WindowWheelUnit::Lines,
            phase: WindowWheelPhase::Moved,
            delta_x,
            delta_y,
        },
    }
}

fn key(id: WindowId, control_path: &str, pressed: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::KeyboardInput {
            control_path: control_path.to_owned(),
            pressed,
        },
    }
}

fn focus(id: WindowId, focused: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::Focused(focused),
    }
}

fn frames_with(events: &[WindowEvent]) -> WindowInputFrames {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    for event in events {
        frames.ingest(event);
    }
    frames
}

fn transitions(frame: &WindowInputFrame) -> Vec<(&str, bool)> {
    frame
        .key_transitions()
        .iter()
        .map(|edge| (edge.control_path.as_str(), edge.pressed))
        .collect()
}

fn button_edges(
    frame: &WindowInputFrame,
    pointer: WindowPointerId,
) -> Vec<(WindowMouseButton, bool)> {
    frame
        .pointer(pointer)
        .map(|pointer| {
            pointer
                .transitions()
                .iter()
                .map(|edge| (edge.button, edge.pressed))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn each_window_retains_its_own_pointer_and_keyboard_facts() {
    let frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 12.0, 34.0),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        key(PRIMARY_WINDOW_ID, "Keyboard/Space", true),
        wheel(PRIMARY_WINDOW_ID, 0.0, 3.0),
    ]);

    let primary = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(primary.cursor_position(), Some([12.0, 34.0]));
    assert!(primary.buttons().contains(WindowMouseButton::Left));
    assert!(primary.is_key_held("Keyboard/Space"));
    assert_eq!(primary.wheel(), [0.0, 3.0]);

    // Nothing was reported for the secondary window, so it has no frame at all.
    assert!(frames.get(SECONDARY).is_none());
    assert_eq!(frames.len(), 1);
}

#[test]
fn events_on_one_window_never_appear_on_another() {
    let frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 5.0, 5.0),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
        wheel(PRIMARY_WINDOW_ID, 1.0, 0.0),
        moved(SECONDARY, 200.0, 100.0),
        key(SECONDARY, "Keyboard/KeyB", true),
    ]);

    let primary = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let secondary = frames.get(SECONDARY).expect("secondary frame");

    assert_eq!(primary.cursor_position(), Some([5.0, 5.0]));
    assert_eq!(secondary.cursor_position(), Some([200.0, 100.0]));

    assert!(primary.buttons().contains(WindowMouseButton::Left));
    assert!(secondary.buttons().is_empty());

    assert!(primary.is_key_held("Keyboard/KeyA"));
    assert!(!primary.is_key_held("Keyboard/KeyB"));
    assert!(secondary.is_key_held("Keyboard/KeyB"));
    assert!(!secondary.is_key_held("Keyboard/KeyA"));

    assert_eq!(primary.wheel(), [1.0, 0.0]);
    assert_eq!(secondary.wheel(), [0.0, 0.0]);
}

#[test]
fn button_and_key_edges_are_kept_in_arrival_order_within_a_frame() {
    let frames = frames_with(&[
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        key(PRIMARY_WINDOW_ID, "Keyboard/Space", true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, false),
        key(PRIMARY_WINDOW_ID, "Keyboard/Space", false),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        key(PRIMARY_WINDOW_ID, "Keyboard/Space", true),
    ]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");

    assert_eq!(
        button_edges(frame, WindowPointerId::MOUSE),
        vec![
            (WindowMouseButton::Left, true),
            (WindowMouseButton::Left, false),
            (WindowMouseButton::Left, true),
        ]
    );
    assert_eq!(
        transitions(frame),
        vec![
            ("Keyboard/Space", true),
            ("Keyboard/Space", false),
            ("Keyboard/Space", true),
        ]
    );
    // The frame still ends held, and the edge queries agree with the order.
    assert!(frame.buttons().contains(WindowMouseButton::Left));
    assert!(frame.is_key_held("Keyboard/Space"));
    let pointer = frame.pointer(WindowPointerId::MOUSE).expect("mouse");
    assert!(pointer.pressed_this_frame(WindowMouseButton::Left));
    assert!(pointer.released_this_frame(WindowMouseButton::Left));
}

#[test]
fn repeated_press_reports_are_not_edges() {
    let frames = frames_with(&[
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Right, true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Right, true),
        // A release for a key this window never saw pressed is not an edge.
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyZ", false),
    ]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");

    assert_eq!(transitions(frame), vec![("Keyboard/KeyA", true)]);
    assert!(frame.is_key_held("Keyboard/KeyA"));
    assert_eq!(
        button_edges(frame, WindowPointerId::MOUSE),
        vec![(WindowMouseButton::Right, true)]
    );
    // The second report of the held key is its auto-repeat: one more press.
    let presses: Vec<_> = frame
        .key_presses()
        .iter()
        .map(|press| press.control_path.as_str())
        .collect();
    assert_eq!(presses, vec!["Keyboard/KeyA", "Keyboard/KeyA"]);
}

#[test]
fn a_new_frame_drops_edges_and_accumulations_but_keeps_held_state() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 8.0, 9.0),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        key(PRIMARY_WINDOW_ID, "Keyboard/Space", true),
        wheel(PRIMARY_WINDOW_ID, 0.0, 2.0),
    ]);

    frames.begin_frame();
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");

    assert!(transitions(frame).is_empty());
    assert!(button_edges(frame, WindowPointerId::MOUSE).is_empty());
    assert_eq!(frame.wheel(), [0.0, 0.0]);
    assert!(
        !frame
            .pointer(WindowPointerId::MOUSE)
            .expect("mouse")
            .moved()
    );

    assert_eq!(frame.cursor_position(), Some([8.0, 9.0]));
    assert!(frame.buttons().contains(WindowMouseButton::Left));
    assert!(frame.is_key_held("Keyboard/Space"));
}

#[test]
fn wheel_accumulates_over_the_frame_and_resets_on_the_next() {
    let mut frames = frames_with(&[
        wheel(PRIMARY_WINDOW_ID, 1.0, 2.0),
        wheel(PRIMARY_WINDOW_ID, 0.5, -3.0),
        wheel(PRIMARY_WINDOW_ID, -0.25, 0.5),
    ]);
    assert_eq!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .wheel(),
        [1.25, -0.5]
    );

    frames.begin_frame();
    frames.ingest(&wheel(PRIMARY_WINDOW_ID, 0.0, 4.0));
    assert_eq!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .wheel(),
        [0.0, 4.0]
    );
}

#[test]
fn pointer_identities_stay_separate_within_one_window() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 10.0, 10.0)]);
    frames.ingest(&touch_moved(PRIMARY_WINDOW_ID, TOUCH, 300.0, 400.0, 0.5));
    frames.ingest(&touch_button(PRIMARY_WINDOW_ID, TOUCH, true));

    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let mouse = frame.pointer(WindowPointerId::MOUSE).expect("mouse");
    let touch = frame.pointer(TOUCH).expect("touch contact");

    assert_eq!(mouse.kind(), WindowPointerKind::Mouse);
    assert_eq!(mouse.position(), [10.0, 10.0]);
    assert!(mouse.buttons().is_empty());

    assert_eq!(touch.kind(), WindowPointerKind::Touch);
    assert_eq!(touch.position(), [300.0, 400.0]);
    assert!(touch.is_held(WindowMouseButton::Left));

    // The window-level convenience facts read the mouse, never a touch contact.
    assert_eq!(frame.cursor_position(), Some([10.0, 10.0]));
    assert!(frame.buttons().is_empty());
    assert_eq!(frame.pointers().count(), 2);
}

#[test]
fn focus_loss_releases_every_key_and_keeps_every_pointer_press() {
    let mut frames = frames_with(&[
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyW", true),
        key(PRIMARY_WINDOW_ID, "Keyboard/ShiftLeft", true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
    ]);
    frames.ingest(&touch_button(PRIMARY_WINDOW_ID, TOUCH, true));

    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");

    assert!(!frame.focused());
    assert!(frame.focus_lost());
    assert!(!frame.is_key_held("Keyboard/KeyW"));
    assert!(!frame.is_key_held("Keyboard/ShiftLeft"));
    assert_eq!(frame.keys_held().count(), 0);

    // The release is reported as an edge, so a consumer sees the key go up
    // instead of losing it silently.
    assert_eq!(
        transitions(frame),
        vec![("Keyboard/KeyW", false), ("Keyboard/ShiftLeft", false)]
    );
    // A pointer that pressed here is still followed by the platform, which
    // reports its release here; losing the keyboard does not end the press.
    assert!(frame.buttons().contains(WindowMouseButton::Left));
    assert!(button_edges(frame, WindowPointerId::MOUSE).is_empty());
    assert!(button_edges(frame, TOUCH).is_empty());

    frames.begin_frame();
    frames.ingest(&button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, false));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert!(!frame.focus_lost());
    assert!(transitions(frame).is_empty());
    assert!(frame.buttons().is_empty());
    assert_eq!(
        button_edges(frame, WindowPointerId::MOUSE),
        vec![(WindowMouseButton::Left, false)]
    );
}

#[test]
fn focus_loss_on_one_window_leaves_the_other_holding_its_keys() {
    let mut frames = frames_with(&[
        key(PRIMARY_WINDOW_ID, "Keyboard/KeyW", true),
        key(SECONDARY, "Keyboard/KeyW", true),
        button(SECONDARY, WindowMouseButton::Right, true),
    ]);

    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));

    let primary = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let secondary = frames.get(SECONDARY).expect("secondary frame");
    assert!(!primary.is_key_held("Keyboard/KeyW"));
    assert!(primary.focus_lost());
    assert!(secondary.is_key_held("Keyboard/KeyW"));
    assert!(secondary.buttons().contains(WindowMouseButton::Right));
    assert!(!secondary.focus_lost());
    assert!(secondary.focused());
}

#[test]
fn regaining_focus_clears_the_loss_and_reports_new_presses() {
    let mut frames = frames_with(&[key(PRIMARY_WINDOW_ID, "Keyboard/KeyW", true)]);
    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));
    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, true));
    frames.ingest(&key(PRIMARY_WINDOW_ID, "Keyboard/KeyW", true));

    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert!(frame.focused());
    assert!(!frame.focus_lost());
    assert!(frame.is_key_held("Keyboard/KeyW"));
    assert_eq!(transitions(frame), vec![("Keyboard/KeyW", true)]);
}

#[test]
fn removing_a_window_drops_its_frame_only() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 1.0, 1.0),
        moved(SECONDARY, 2.0, 2.0),
    ]);

    assert!(frames.remove(SECONDARY).is_some());
    assert!(frames.get(SECONDARY).is_none());
    assert!(frames.get(PRIMARY_WINDOW_ID).is_some());
    assert_eq!(frames.len(), 1);
    assert!(!frames.is_empty());
}

#[test]
fn window_lifecycle_events_never_materialize_an_input_frame() {
    let frames = frames_with(&[
        WindowEvent {
            id: SECONDARY,
            kind: WindowEventKind::Resized {
                width: 800,
                height: 600,
            },
        },
        WindowEvent {
            id: SECONDARY,
            kind: WindowEventKind::Minimized(true),
        },
        WindowEvent {
            id: SECONDARY,
            kind: WindowEventKind::CloseRequested,
        },
    ]);

    assert!(frames.is_empty());
    assert!(frames.get(SECONDARY).is_none());
}

#[test]
fn button_mask_iterates_every_held_button() {
    let mut buttons = WindowMouseButtons::EMPTY;
    assert!(buttons.is_empty());
    buttons.insert(WindowMouseButton::Middle);
    buttons.insert(WindowMouseButton::Left);
    assert_eq!(
        buttons.iter().collect::<Vec<_>>(),
        vec![WindowMouseButton::Left, WindowMouseButton::Middle]
    );
    buttons.remove(WindowMouseButton::Left);
    assert_eq!(
        buttons.iter().collect::<Vec<_>>(),
        vec![WindowMouseButton::Middle]
    );
    assert!(!buttons.is_empty());
}

#[test]
fn a_touch_contact_keeps_the_pressure_it_reported() {
    let mut frames = frames_with(&[
        touch_moved(PRIMARY_WINDOW_ID, TOUCH, 20.0, 30.0, 0.25),
        touch_button(PRIMARY_WINDOW_ID, TOUCH, true),
    ]);

    let touch = frames
        .get(PRIMARY_WINDOW_ID)
        .expect("primary frame")
        .pointer(TOUCH)
        .expect("touch contact");
    assert_eq!(touch.pressure(), 0.25);

    // The contact lifts: the force it reported belonged to that contact.
    frames.begin_frame();
    frames.ingest(&touch_button(PRIMARY_WINDOW_ID, TOUCH, false));
    let touch = frames
        .get(PRIMARY_WINDOW_ID)
        .expect("primary frame")
        .pointer(TOUCH)
        .expect("touch contact");
    assert_eq!(touch.pressure(), 0.0);
}

#[test]
fn a_pressure_report_outside_the_unit_interval_is_clamped() {
    let frames = frames_with(&[touch_moved(PRIMARY_WINDOW_ID, TOUCH, 1.0, 1.0, 4.0)]);
    assert_eq!(
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .pointer(TOUCH)
            .expect("touch contact")
            .pressure(),
        1.0
    );
}

#[test]
fn a_mouse_without_a_force_sensor_derives_pressure_from_its_buttons() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 5.0, 5.0)]);
    let pressure = |frames: &WindowInputFrames| {
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .pointer(WindowPointerId::MOUSE)
            .expect("mouse")
            .pressure()
    };
    assert_eq!(pressure(&frames), 0.0);

    frames.ingest(&button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true));
    assert_eq!(pressure(&frames), 1.0);

    frames.ingest(&button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, false));
    assert_eq!(pressure(&frames), 0.0);
}

#[test]
fn a_pointer_reports_the_movement_inside_this_frame_only() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 10.0, 10.0)]);
    let delta = |frames: &WindowInputFrames| {
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .pointer(WindowPointerId::MOUSE)
            .expect("mouse")
            .delta()
    };
    // The first report is movement from the origin the pointer was created at.
    assert_eq!(delta(&frames), [10.0, 10.0]);

    frames.begin_frame();
    assert_eq!(delta(&frames), [0.0, 0.0]);

    frames.ingest(&moved(PRIMARY_WINDOW_ID, 14.0, 7.0));
    assert_eq!(delta(&frames), [4.0, -3.0]);
}

#[test]
fn a_contact_keeps_its_pressure_through_focus_loss_until_it_lifts() {
    let mut frames = frames_with(&[
        touch_moved(PRIMARY_WINDOW_ID, TOUCH, 20.0, 30.0, 0.75),
        touch_button(PRIMARY_WINDOW_ID, TOUCH, true),
    ]);

    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));
    let touch = |frames: &WindowInputFrames| {
        frames
            .get(PRIMARY_WINDOW_ID)
            .expect("primary frame")
            .pointer(TOUCH)
            .expect("touch contact")
            .clone()
    };
    assert_eq!(touch(&frames).pressure(), 0.75);
    assert!(touch(&frames).is_held(WindowMouseButton::Left));

    frames.ingest(&touch_button(PRIMARY_WINDOW_ID, TOUCH, false));
    assert_eq!(touch(&frames).pressure(), 0.0);
    assert!(touch(&frames).buttons().is_empty());
}
