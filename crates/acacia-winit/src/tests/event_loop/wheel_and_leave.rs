use acacia_input_core::PointerId;
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerButton, PointerKind, WindowEvent, WindowEventKind, WindowInputFrames, WindowWheelPhase,
    WindowWheelUnit,
};
use winit::dpi::{LogicalPosition, PhysicalPosition};
use winit::event::{MouseScrollDelta, TouchPhase};

use super::super::input::{
    TouchKind, pointer_left_window_event, touch_window_events, web_window_pointer_events, web_window_pointer_position,
    wheel_window_event,
};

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
    // A pen holds a finger slot for gameplay, but winit reports it to the
    // window as the mouse, so only its cancel is new to the window.
    for (pointer_type, slot) in [("mouse", None), ("pen", Some(0))] {
        let events = |phase| web_window_pointer_events(pointer_type, phase, slot, [4.0, 5.0], Some(0.5));
        assert_eq!(events(TouchKind::Canceled), vec![cancel.clone()], "{pointer_type}");
        for phase in [TouchKind::Began, TouchKind::Moved, TouchKind::Ended] {
            assert_eq!(events(phase), Vec::new(), "{pointer_type}");
        }
    }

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

#[test]
fn a_browser_finger_is_the_window_touch_pointer_of_its_finger_slot() {
    let at = [12.0, 34.0];
    for phase in [
        TouchKind::Began,
        TouchKind::Moved,
        TouchKind::Ended,
        TouchKind::Canceled,
    ] {
        assert_eq!(
            web_window_pointer_events("touch", phase, Some(1), at, Some(0.5)),
            touch_window_events(1, phase, at, Some(0.5))
        );
        // A finger past the last slot is dropped, as its gameplay contact is.
        assert_eq!(
            web_window_pointer_events("touch", phase, None, at, Some(0.5)),
            Vec::new()
        );
    }

    // The finger presses and lifts on its own pointer; the mouse sees none of it.
    let mut events = web_window_pointer_events("touch", TouchKind::Began, Some(0), at, Some(0.5));
    events.extend(web_window_pointer_events(
        "touch",
        TouchKind::Ended,
        Some(0),
        [13.0, 35.0],
        Some(0.0),
    ));
    let frames = frames_with(events);
    let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary window");
    assert!(frame.pointer(PointerId::MOUSE).is_none());
    let finger = frame.pointer(PointerId(1)).expect("finger");
    assert_eq!(finger.kind(), PointerKind::Touch);
    assert_eq!(finger.position(), [13.0, 35.0]);
    assert!(finger.pressed_this_frame(PointerButton::Left));
    assert!(finger.released_this_frame(PointerButton::Left));
    assert!(finger.buttons().is_empty());
}

#[test]
fn a_browser_finger_lands_where_winit_places_the_mouse_at_any_render_scale() {
    let device_pixel_ratio = 2.0;
    let offset = [100.5, 50.25];
    // winit places the mouse at the CSS offset times devicePixelRatio, and
    // the event loop turns its cursor move into this window event.
    let mouse: PhysicalPosition<f64> = LogicalPosition::new(offset[0], offset[1]).to_physical(device_pixel_ratio);
    let mouse_moved = WindowEventKind::PointerMoved {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        x: mouse.x as f32,
        y: mouse.y as f32,
        pressure: None,
    };
    // Canvases rendering at fewer and at more backing pixels per CSS pixel
    // than devicePixelRatio: the finger's window position never follows
    // the backing pixels the bridge hands gameplay.
    for render_scale in [0.5, 1.0, 3.0] {
        let backing = [(offset[0] * render_scale) as f32, (offset[1] * render_scale) as f32];
        let finger_at = web_window_pointer_position(offset, device_pixel_ratio);
        assert_eq!(finger_at, [201.0, 100.5]);
        assert_ne!(finger_at, backing);

        let mut events = vec![mouse_moved.clone()];
        events.extend(web_window_pointer_events(
            "touch",
            TouchKind::Began,
            Some(0),
            finger_at,
            Some(0.5),
        ));
        let frames = frames_with(events);
        let frame = frames.get(PRIMARY_WINDOW_ID).expect("primary window");
        let position = |pointer| frame.pointer(pointer).expect("pointer").position();
        assert_eq!(position(PointerId(1)), position(PointerId::MOUSE));
    }
}
