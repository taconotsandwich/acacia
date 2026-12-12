use super::*;

fn left(id: WindowId, pointer: PointerId, ends_press: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerLeft { pointer, ends_press },
    }
}

fn wheel_in(id: WindowId, unit: WindowWheelUnit, delta_x: f32, delta_y: f32) -> WindowEvent {
    phased_wheel(id, unit, WindowWheelPhase::Moved, [delta_x, delta_y])
}

fn phased_wheel(
    id: WindowId,
    unit: WindowWheelUnit,
    phase: WindowWheelPhase,
    [delta_x, delta_y]: [f32; 2],
) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerWheel {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            unit,
            phase,
            delta_x,
            delta_y,
        },
    }
}

fn mouse(frames: &WindowInputFrames, id: WindowId) -> &WindowPointer {
    frames
        .get(id)
        .and_then(|frame| frame.pointer(PointerId::MOUSE))
        .expect("mouse")
}

#[test]
fn a_pointer_that_leaves_holding_nothing_is_outside_until_it_is_reported_inside() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 10.0, 20.0)]);
    assert!(!mouse(&frames, PRIMARY_WINDOW_ID).is_outside());

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false));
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
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
    ]);

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false));
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert!(!pointer.is_outside());
    assert!(pointer.buttons().contains(PointerButton::Left));
    assert!(pointer.transitions().is_empty());
}

/// X11 reports a press dragged out of the window and back as a leave, motion
/// outside and back inside, and no leave after the release, so a press that
/// left once still lets go inside.
#[test]
fn a_press_dragged_out_and_back_lets_go_inside() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false),
        moved(PRIMARY_WINDOW_ID, -30.0, 20.0),
        moved(PRIMARY_WINDOW_ID, 12.0, 20.0),
    ]);

    frames.begin_frame();
    frames.ingest(&button(PRIMARY_WINDOW_ID, PointerButton::Left, false));
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert!(!pointer.is_outside());
    assert!(!pointer.transitions()[0].sample.outside);
    assert!(!pointer.transitions()[0].canceled, "a release is no cancel");
    assert_eq!(pointer.position(), [12.0, 20.0]);
}

/// A press let go outside the window ends there through the leave the
/// platform reports once the press stops holding the pointer: X11 sends one
/// as the release ends its grab, and Wayland sends none before it.
#[test]
fn a_press_let_go_outside_ends_outside_on_the_leave_that_follows() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false),
        moved(PRIMARY_WINDOW_ID, -30.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, false),
    ]);

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false));
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert!(pointer.is_outside());
    assert!(pointer.buttons().is_empty());
    assert!(pointer.transitions().is_empty());
}

#[test]
fn leaving_that_ends_the_press_releases_every_button_outside() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        button(PRIMARY_WINDOW_ID, PointerButton::Right, true),
    ]);

    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, PointerId::MOUSE, true));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let pointer = frame.pointer(PointerId::MOUSE).expect("mouse");
    assert!(pointer.is_outside());
    assert!(pointer.buttons().is_empty());
    assert_eq!(
        button_edges(frame, PointerId::MOUSE),
        vec![(PointerButton::Left, false), (PointerButton::Right, false)]
    );
    assert!(
        pointer
            .transitions()
            .iter()
            .all(|edge| edge.canceled && edge.sample.outside && edge.sample.position == [10.0, 20.0])
    );
}

#[test]
fn a_press_held_through_focus_loss_ends_outside_once_the_pointer_leaves() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
    ]);

    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).is_held(PointerButton::Left));

    // Without focus, a platform may hand the release to another window, so a
    // pointer that leaves now lets go outside.
    frames.begin_frame();
    frames.ingest(&left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let pointer = frame.pointer(PointerId::MOUSE).expect("mouse");
    assert!(pointer.is_outside());
    assert!(pointer.buttons().is_empty());
    assert_eq!(
        button_edges(frame, PointerId::MOUSE),
        vec![(PointerButton::Left, false)]
    );
    assert!(pointer.transitions()[0].sample.outside);
    assert!(pointer.transitions()[0].canceled, "the press was never let go here");
}

#[test]
fn a_press_that_left_the_window_ends_outside_when_the_window_loses_focus() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false),
        // The platform keeps reporting the held pointer past the window edge.
        moved(PRIMARY_WINDOW_ID, -30.0, 20.0),
    ]);
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).is_held(PointerButton::Left));

    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let pointer = frame.pointer(PointerId::MOUSE).expect("mouse");
    assert!(pointer.is_outside());
    assert!(pointer.buttons().is_empty());
    assert_eq!(
        button_edges(frame, PointerId::MOUSE),
        vec![(PointerButton::Left, false)]
    );

    // A release the platform still delivers is no second edge.
    frames.begin_frame();
    frames.ingest(&button(PRIMARY_WINDOW_ID, PointerButton::Left, false));
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).transitions().is_empty());
}

#[test]
fn a_press_that_ended_leaves_nothing_behind_for_the_next_one() {
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false),
        moved(PRIMARY_WINDOW_ID, 12.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, false),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
    ]);

    frames.begin_frame();
    frames.ingest(&focus(PRIMARY_WINDOW_ID, false));
    let pointer = mouse(&frames, PRIMARY_WINDOW_ID);
    assert!(pointer.is_held(PointerButton::Left));
    assert!(!pointer.is_outside());
    assert!(pointer.transitions().is_empty());
}

#[test]
fn leaving_one_window_leaves_the_pointer_on_another_inside() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 10.0, 20.0), moved(SECONDARY, 30.0, 40.0)]);

    frames.ingest(&left(PRIMARY_WINDOW_ID, PointerId::MOUSE, false));
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).is_outside());
    assert!(!mouse(&frames, SECONDARY).is_outside());
}

#[test]
fn leaving_a_window_the_pointer_was_never_reported_on_changes_nothing() {
    let mut frames = frames_with(&[left(SECONDARY, PointerId::MOUSE, false)]);
    assert!(frames.is_empty());
    assert!(frames.get(SECONDARY).is_none());

    frames.ingest(&key(SECONDARY, "Keyboard/Space", true));
    frames.ingest(&left(SECONDARY, PointerId::MOUSE, true));
    let frame = frames.get(SECONDARY).expect("secondary frame");
    assert!(frame.pointer(PointerId::MOUSE).is_none());
    assert!(frame.is_key_held("Keyboard/Space"));
}

#[test]
fn a_wheel_line_carries_sixty_logical_pixels_at_any_scale() {
    let frames = frames_with(&[wheel_in(PRIMARY_WINDOW_ID, WindowWheelUnit::Lines, 0.5, -2.0)]);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel(), [0.5, -2.0]);
    assert_eq!(frame.wheel_travel(1.0), [30.0, -120.0]);
    assert_eq!(frame.wheel_travel(2.0), [30.0, -120.0]);
}

#[test]
fn a_wheel_pixel_is_the_physical_pixel_it_was_reported_as() {
    let frames = frames_with(&[wheel_in(PRIMARY_WINDOW_ID, WindowWheelUnit::Pixels, -30.0, 120.0)]);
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
    let wheel = |unit, delta| WindowWheel {
        unit,
        phase: WindowWheelPhase::Moved,
        delta,
    };
    frames.drive_wheel(PRIMARY_WINDOW_ID, wheel(WindowWheelUnit::Pixels, [0.0, -60.0]));
    frames.drive_wheel(PRIMARY_WINDOW_ID, wheel(WindowWheelUnit::Lines, [0.0, -1.0]));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert_eq!(frame.wheel_travel(1.0), [0.0, -120.0]);
}

#[test]
fn a_frame_keeps_every_wheel_report_in_order_with_its_phase() {
    use WindowWheelPhase::{Ended, Moved, Started};
    let mut frames = frames_with(&[
        phased_wheel(PRIMARY_WINDOW_ID, WindowWheelUnit::Pixels, Started, [0.0, 0.0]),
        phased_wheel(PRIMARY_WINDOW_ID, WindowWheelUnit::Pixels, Moved, [0.0, -24.0]),
        phased_wheel(PRIMARY_WINDOW_ID, WindowWheelUnit::Lines, Moved, [0.0, 1.0]),
        phased_wheel(PRIMARY_WINDOW_ID, WindowWheelUnit::Pixels, Ended, [0.0, 0.0]),
    ]);
    let wheels = mouse(&frames, PRIMARY_WINDOW_ID).wheels().to_vec();
    assert_eq!(
        wheels.iter().map(|wheel| wheel.phase).collect::<Vec<_>>(),
        vec![Started, Moved, Moved, Ended]
    );
    assert_eq!(wheels[1].travel(2.0), [0.0, -12.0]);
    assert_eq!(wheels[2].travel(2.0), [0.0, 60.0]);
    assert_eq!(mouse(&frames, PRIMARY_WINDOW_ID).wheel_travel(2.0), [0.0, 48.0]);

    frames.begin_frame();
    assert!(mouse(&frames, PRIMARY_WINDOW_ID).wheels().is_empty());
}

fn motion(id: WindowId, delta_x: f32, delta_y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::MouseMotion { delta_x, delta_y },
    }
}

/// Raw motion adds up over the frame and lasts it only. It moves no cursor:
/// a locked cursor stays where it was, so its position and delta stay put.
#[test]
fn mouse_motion_adds_up_over_the_frame_and_moves_no_cursor() {
    let mut frames = frames_with(&[moved(PRIMARY_WINDOW_ID, 10.0, 20.0)]);
    frames.begin_frame();
    frames.ingest(&motion(PRIMARY_WINDOW_ID, 3.0, -2.0));
    frames.ingest(&motion(PRIMARY_WINDOW_ID, 1.5, 0.5));
    let mouse_now = mouse(&frames, PRIMARY_WINDOW_ID);
    assert_eq!(mouse_now.motion(), [4.5, -1.5]);
    assert_eq!(mouse_now.position(), [10.0, 20.0]);
    assert_eq!(mouse_now.delta(), [0.0, 0.0]);
    assert!(!mouse_now.moved());

    frames.begin_frame();
    assert_eq!(mouse(&frames, PRIMARY_WINDOW_ID).motion(), [0.0, 0.0]);
}

fn cancel(id: WindowId, pointer: PointerId, kind: PointerKind) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerCancel { pointer, kind },
    }
}

#[test]
fn a_cancelled_press_lets_go_of_every_button_as_cancelled() {
    let touch = PointerId(9);
    let contact = |pressed| WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::PointerButton {
            pointer: touch,
            kind: PointerKind::Touch,
            button: PointerButton::Left,
            pressed,
        },
    };
    let mut frames = frames_with(&[
        moved(PRIMARY_WINDOW_ID, 10.0, 20.0),
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        button(PRIMARY_WINDOW_ID, PointerButton::Right, true),
        contact(true),
    ]);

    frames.begin_frame();
    frames.ingest(&cancel(PRIMARY_WINDOW_ID, PointerId::MOUSE, PointerKind::Mouse));
    frames.ingest(&cancel(PRIMARY_WINDOW_ID, touch, PointerKind::Touch));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    let mouse = frame.pointer(PointerId::MOUSE).expect("mouse");
    assert!(mouse.buttons().is_empty());
    assert!(!mouse.is_outside(), "a cancelled mouse stays where it is");
    assert_eq!(
        button_edges(frame, PointerId::MOUSE),
        vec![(PointerButton::Left, false), (PointerButton::Right, false)]
    );
    assert!(mouse.transitions().iter().all(|edge| edge.canceled));
    let contact = frame.pointer(touch).expect("touch");
    assert!(contact.buttons().is_empty());
    assert!(contact.is_outside(), "a cancelled contact is gone");
    assert!(contact.transitions().iter().all(|edge| edge.canceled));

    // A pointer the window never saw, or one holding nothing, cancels nothing.
    frames.begin_frame();
    frames.ingest(&cancel(PRIMARY_WINDOW_ID, PointerId::MOUSE, PointerKind::Mouse));
    frames.ingest(&cancel(PRIMARY_WINDOW_ID, PointerId(77), PointerKind::Touch));
    frames.ingest(&cancel(SECONDARY, PointerId::MOUSE, PointerKind::Mouse));
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary frame");
    assert!(button_edges(frame, PointerId::MOUSE).is_empty());
    assert!(frame.pointer(PointerId(77)).is_none());
    assert!(frames.get(SECONDARY).is_none(), "a cancel builds no frame");
}
