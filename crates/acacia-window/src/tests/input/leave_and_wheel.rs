use super::*;

fn left(id: WindowId, pointer: WindowPointerId, ends_press: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerLeft {
            pointer,
            ends_press,
        },
    }
}

fn wheel_in(id: WindowId, unit: WindowWheelUnit, delta_x: f32, delta_y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerWheel {
            pointer: WindowPointerId::MOUSE,
            kind: WindowPointerKind::Mouse,
            unit,
            delta_x,
            delta_y,
        },
    }
}

fn mouse(frames: &WindowInputFrames, id: WindowId) -> &WindowPointer {
    frames
        .get(id)
        .and_then(|frame| frame.pointer(WindowPointerId::MOUSE))
        .expect("mouse")
}

#[test]
fn a_pointer_that_leaves_holding_nothing_is_outside_until_it_is_reported_inside() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 10.0, 20.0)]);
    assert!(!mouse(&frames, PRIMARY_WINDOW_ID).is_outside());

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, WindowPointerId::MOUSE, false));
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert!(pointer.is_outside());
    assert!(pointer.sample().outside);
    assert_eq!(pointer.position(), [10.0, 20.0]);
    assert!(pointer.transitions().is_empty());

    // Staying outside is retained across frames.
    frames.begin_frame();
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).is_outside());

    frames.ingest(&moved(PRIMARY_WINDOW_ID, 11.0, 21.0));
    assert!(!mouse(&frames, PRIMARY_WINDOW_ID).is_outside());
    assert!(!mouse(&frames, PRIMARY_WINDOW_ID).sample().outside);
}

#[test]
fn a_pointer_holding_a_button_stays_the_windows_when_it_leaves() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
    ]);

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, WindowPointerId::MOUSE, false));
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert!(!pointer.is_outside());
    assert!(pointer.buttons().contains(WindowMouseButton::Left));
    assert!(pointer.transitions().is_empty());
}

#[test]
fn leaving_that_ends_the_press_releases_every_button_outside() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Left, true),
        button(PRIMARY_WINDOW_ID, WindowMouseButton::Right, true),
    ]);

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, WindowPointerId::MOUSE, true));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let pointer = frame.pointer(WindowPointerId::MOUSE).expect("mouse");
    assert!(pointer.is_outside());
    assert!(pointer.buttons().is_empty());
    assert_eq!(
        button_edges(frame, WindowPointerId::MOUSE),
        vec![
            (WindowMouseButton::Left, false),
            (WindowMouseButton::Right, false)
        ]
    );
    assert!(pointer
        .transitions()
        .iter()
        .all(|edge| edge.sample.outside && edge.sample.position == [10.0, 20.0]));
}

#[test]
fn leaving_one_window_leaves_the_pointer_on_another_inside() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        moved(SECONDARY, 30.0, 40.0),
    ]);

    frames.ingest(&left(PRIMARY_WINDOW_ID, WindowPointerId::MOUSE, false));
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).is_outside());
    assert!(!mouse(&frames, SECONDARY).is_outside());
}

#[test]
fn leaving_a_window_the_pointer_was_never_reported_on_changes_nothing() {
    let mut frames = frames_with(&[left(SECONDARY, WindowPointerId::MOUSE, false)]);
    assert!(frames.is_empty());
    assert!(frames.get(SECONDARY).is_none());

    frames.ingest(&key(SECONDARY, "Keyboard/Space", true));
    frames.ingest(&left(SECONDARY, WindowPointerId::MOUSE, true));
    let frame = frames.get(SECONDARY).expect("secondary frame");
    assert!(frame.pointer(WindowPointerId::MOUSE).is_none());
    assert!(frame.is_key_held("Keyboard/Space"));
}

#[test]
fn a_wheel_line_carries_sixty_logical_pixels_at_any_scale() {
    let frames = frames_with(&[wheel_in(
        PRIMARY_WINDOW_ID,
        WindowWheelUnit::Lines,
        0.5,
        -2.0,
    )]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel(), [0.5, -2.0]);
    assert_eq!(frame.wheel_travel(1.0), [30.0, -120.0]);
    assert_eq!(frame.wheel_travel(2.0), [30.0, -120.0]);
}

#[test]
fn a_wheel_pixel_is_the_physical_pixel_it_was_reported_as() {
    let frames = frames_with(&[wheel_in(
        PRIMARY_WINDOW_ID,
        WindowWheelUnit::Pixels,
        -30.0,
        120.0,
    )]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel_travel(1.0), [-30.0, 120.0]);
    assert_eq!(frame.wheel_travel(2.0), [-15.0, 60.0]);
}

#[test]
fn lines_and_pixels_in_one_frame_each_carry_their_own_distance() {
    let mut frames = frames_with(&[
        wheel_in(PRIMARY_WINDOW_ID, WindowWheelUnit::Lines, 0.0, 1.0),
        wheel_in(PRIMARY_WINDOW_ID, WindowWheelUnit::Pixels, 0.0, 120.0),
    ]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel(), [0.0, 121.0]);
    assert_eq!(frame.wheel_travel(2.0), [0.0, 120.0]);

    frames.begin_frame();
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel_travel(2.0), [0.0, 0.0]);
}

#[test]
fn a_driven_wheel_counts_in_the_unit_it_names() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.drive_wheel(PRIMARY_WINDOW_ID, WindowWheelUnit::Pixels, [0.0, -60.0]);
    frames.drive_wheel(PRIMARY_WINDOW_ID, WindowWheelUnit::Lines, [0.0, -1.0]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel_travel(1.0), [0.0, -120.0]);
}
