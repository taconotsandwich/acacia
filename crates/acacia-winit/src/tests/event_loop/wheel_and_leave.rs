use acacia_window::{
    PRIMARY_WINDOW_ID, PointerButton, PointerId, PointerKind, WindowEvent, WindowEventKind, WindowInputFrames,
    WindowWheelPhase, WindowWheelUnit,
};
use winit::dpi::PhysicalPosition;
use winit::event::{MouseScrollDelta, TouchPhase};

use super::super::input::{pointer_left_window_event, web_pointer_cancel_event, wheel_window_event};

fn frames_with(kinds: Vec<WindowEventKind>) -> WindowInputFrames {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    for kind in kinds {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind,
        });
    }
    frames
}

fn travel(delta: MouseScrollDelta, scale_factor: f32) -> [f32; 2] {
    frames_with(vec![wheel_window_event(delta, TouchPhase::Moved)])
        .get(PRIMARY_WINDOW_ID)
        .expect("primary frame")
        .wheel_travel(scale_factor)
}

#[test]
fn a_line_delta_counts_in_lines_with_winits_sign() {
    assert_eq!(
        wheel_window_event(MouseScrollDelta::LineDelta(-0.5, 1.0), TouchPhase::Moved),
        WindowEventKind::PointerWheel {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            unit: WindowWheelUnit::Lines,
            phase: WindowWheelPhase::Moved,
            delta_x: -0.5,
            delta_y: 1.0,
        }
    );
}

#[test]
fn a_pixel_delta_counts_in_physical_pixels_with_winits_sign() {
    assert_eq!(
        wheel_window_event(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(12.0, -240.0)),
            TouchPhase::Moved
        ),
        WindowEventKind::PointerWheel {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            unit: WindowWheelUnit::Pixels,
            phase: WindowWheelPhase::Moved,
            delta_x: 12.0,
            delta_y: -240.0,
        }
    );
}

#[test]
fn a_wheel_report_keeps_the_gesture_phase_winit_gave_it() {
    let phases = [
        (TouchPhase::Started, WindowWheelPhase::Started),
        (TouchPhase::Moved, WindowWheelPhase::Moved),
        (TouchPhase::Ended, WindowWheelPhase::Ended),
        (TouchPhase::Cancelled, WindowWheelPhase::Cancelled),
    ];
    for (winit, phase) in phases {
        let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 8.0));
        let frames = frames_with(vec![wheel_window_event(delta, winit)]);
        let wheels = frames
            .get(PRIMARY_WINDOW_ID)
            .and_then(|frame| frame.pointer(PointerId::MOUSE))
            .expect("mouse")
            .wheels()
            .to_vec();
        assert_eq!(wheels.len(), 1);
        assert_eq!(wheels[0].phase, phase);
        assert_eq!(wheels[0].delta, [0.0, 8.0]);
    }
}

#[test]
fn a_wheel_notch_and_a_trackpad_swipe_each_travel_slints_distance() {
    // X11 reports one notch of button 4 as a line up: winit's positive y, which
    // moves the content down by Slint's 60 logical pixels at any scale.
    assert_eq!(travel(MouseScrollDelta::LineDelta(0.0, 1.0), 1.0), [0.0, 60.0]);
    assert_eq!(travel(MouseScrollDelta::LineDelta(0.0, -1.0), 2.0), [0.0, -60.0]);
    // A pixel delta is physical, so it covers half as many logical pixels on a
    // window drawn at twice the scale.
    assert_eq!(
        travel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(-30.0, 240.0)), 2.0),
        [-15.0, 120.0]
    );
}

#[test]
fn leaving_ends_a_held_press_only_on_the_web() {
    assert_eq!(
        pointer_left_window_event(),
        WindowEventKind::PointerLeft {
            pointer: PointerId::MOUSE,
            ends_press: cfg!(target_arch = "wasm32"),
        }
    );

    let moved = WindowEventKind::PointerMoved {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        x: 10.0,
        y: 20.0,
        pressure: None,
    };
    let press = |pressed| WindowEventKind::PointerButton {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        button: PointerButton::Left,
        pressed,
    };
    let mut frames = frames_with(vec![moved, press(true), pointer_left_window_event()]);
    let mouse = |frames: &WindowInputFrames| {
        frames
            .get(PRIMARY_WINDOW_ID)
            .and_then(|frame| frame.pointer(PointerId::MOUSE))
            .map(|pointer| (pointer.is_outside(), pointer.buttons().is_empty()))
            .expect("mouse")
    };
    // A native window keeps the pointer that left holding a button.
    assert_eq!(mouse(&frames), (false, false));

    // Releasing outside, then the leave the platform reports after it, leaves
    // the pointer over nothing.
    for kind in [press(false), pointer_left_window_event()] {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind,
        });
    }
    assert_eq!(mouse(&frames), (true, true));
}

#[test]
fn a_browser_cancel_ends_the_press_of_the_pointer_winit_reported_it_on() {
    let cancel = WindowEventKind::PointerCancel {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
    };
    assert_eq!(web_pointer_cancel_event("mouse"), Some(cancel.clone()));
    assert_eq!(web_pointer_cancel_event("pen"), Some(cancel.clone()));
    assert_eq!(web_pointer_cancel_event("touch"), None);

    let press = WindowEventKind::PointerButton {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        button: PointerButton::Left,
        pressed: true,
    };
    let frames = frames_with(vec![press, cancel]);
    let mouse = frames
        .get(PRIMARY_WINDOW_ID)
        .and_then(|frame| frame.pointer(PointerId::MOUSE))
        .expect("mouse");
    // The press ends cancelled, not released, and the cursor stays over the
    // canvas.
    let ends: Vec<_> = mouse
        .transitions()
        .iter()
        .map(|edge| (edge.button, edge.pressed, edge.canceled))
        .collect();
    assert_eq!(
        ends,
        vec![(PointerButton::Left, true, false), (PointerButton::Left, false, true)]
    );
    assert!(mouse.buttons().is_empty());
    assert!(!mouse.is_outside());
}
