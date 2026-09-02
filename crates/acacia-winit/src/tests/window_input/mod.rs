use super::*;

use acacia_window::{
    WindowEvent, WindowEventKind, WindowId, WindowInputFrames, WindowPointerKind, PRIMARY_WINDOW_ID,
};

const SECONDARY: WindowId = WindowId(1);

fn moved(id: WindowId, x: f32, y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerMoved {
            pointer: WindowPointerId::MOUSE,
            kind: WindowPointerKind::Mouse,
            x,
            y,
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

/// Fold backend events into per-window frames, then adapt one window's frame
/// the way the frame boundary does for the primary window.
fn adapt(window: WindowId, events: &[WindowEvent]) -> Vec<(String, ActionValue)> {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    for event in events {
        frames.ingest(event);
    }
    let mut adapted = Vec::new();
    if let Some(frame) = frames.get(window) {
        adapt_gameplay_input(frame, |event| {
            adapted.push((event.control_path, event.value));
        });
    }
    adapted
}

#[test]
fn primary_gameplay_input_reads_the_window_frame() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            moved(PRIMARY_WINDOW_ID, 40.0, 60.0),
            button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
            key(PRIMARY_WINDOW_ID, "Keyboard/Space", true),
        ],
    );

    assert_eq!(
        adapted,
        vec![
            (
                "Mouse/Position".to_string(),
                ActionValue::Vector2([40.0, 60.0])
            ),
            ("Mouse/LeftButton".to_string(), ActionValue::Bool(true)),
            ("Keyboard/Space".to_string(), ActionValue::Bool(true)),
        ]
    );
}

#[test]
fn a_press_and_release_inside_one_frame_stays_two_edges_in_order() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            button(PRIMARY_WINDOW_ID, WindowMouseButton::Right, true),
            button(PRIMARY_WINDOW_ID, WindowMouseButton::Right, false),
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", false),
        ],
    );

    assert_eq!(
        adapted,
        vec![
            ("Mouse/RightButton".to_string(), ActionValue::Bool(true)),
            ("Mouse/RightButton".to_string(), ActionValue::Bool(false)),
            ("Keyboard/KeyA".to_string(), ActionValue::Bool(true)),
            ("Keyboard/KeyA".to_string(), ActionValue::Bool(false)),
        ]
    );
}

#[test]
fn wheel_reaches_gameplay_as_one_accumulated_scroll_delta() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            wheel(PRIMARY_WINDOW_ID, 0.0, 1.5),
            wheel(PRIMARY_WINDOW_ID, 0.0, 2.5),
        ],
    );

    assert_eq!(
        adapted,
        vec![(
            "Mouse/ScrollDelta".to_string(),
            ActionValue::Vector2([0.0, 4.0])
        )]
    );
}

#[test]
fn a_still_frame_adapts_to_nothing() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.ingest(&moved(PRIMARY_WINDOW_ID, 3.0, 4.0));
    frames.ingest(&button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true));

    // Next frame: nothing new was reported, so the held state repeats no events.
    frames.begin_frame();
    let mut adapted = Vec::new();
    adapt_gameplay_input(
        frames.get(PRIMARY_WINDOW_ID).expect("primary frame"),
        |event| adapted.push(event.control_path),
    );
    assert!(adapted.is_empty());
}

#[test]
fn only_the_primary_windows_facts_reach_gameplay() {
    let events = [
        moved(SECONDARY, 11.0, 12.0),
        button(SECONDARY, WindowMouseButton::Left, true),
        key(SECONDARY, "Keyboard/Escape", true),
        wheel(SECONDARY, 0.0, 1.0),
    ];

    assert!(adapt(PRIMARY_WINDOW_ID, &events).is_empty());
    assert_eq!(adapt(SECONDARY, &events).len(), 4);
}

#[test]
fn focus_loss_releases_gameplay_input_held_by_the_window() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.ingest(&key(PRIMARY_WINDOW_ID, "Keyboard/KeyW", true));
    frames.ingest(&button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true));

    frames.begin_frame();
    frames.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Focused(false),
    });

    let mut adapted = Vec::new();
    adapt_gameplay_input(
        frames.get(PRIMARY_WINDOW_ID).expect("primary frame"),
        |event| adapted.push((event.control_path, event.value)),
    );
    assert_eq!(
        adapted,
        vec![
            ("Mouse/LeftButton".to_string(), ActionValue::Bool(false)),
            ("Keyboard/KeyW".to_string(), ActionValue::Bool(false)),
        ]
    );
}

#[test]
fn buttons_without_a_gameplay_control_are_dropped() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            button(PRIMARY_WINDOW_ID, WindowMouseButton::Other, true),
            button(PRIMARY_WINDOW_ID, WindowMouseButton::Middle, true),
        ],
    );

    assert_eq!(
        adapted,
        vec![("Mouse/MiddleButton".to_string(), ActionValue::Bool(true))]
    );
}

#[test]
fn adapted_events_carry_the_raw_input_device() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.ingest(&moved(PRIMARY_WINDOW_ID, 1.0, 2.0));

    let mut devices = Vec::new();
    adapt_gameplay_input(
        frames.get(PRIMARY_WINDOW_ID).expect("primary frame"),
        |event| devices.push(event.device_id),
    );
    assert_eq!(devices, vec![DeviceId(0)]);
}
