use super::*;
use acacia_core::{Vector2, WindowId};

use acacia_input_core::PointerId;
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerButton, PointerKind, WindowEvent, WindowEventKind, WindowInputFrames, WindowWheelPhase,
    WindowWheelUnit,
};

const SECONDARY: WindowId = acacia_core::engine::window_id_from_raw(1);

fn moved(id: WindowId, x: f32, y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerMoved {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            x,
            y,
            pressure: None,
        },
    }
}

fn button(id: WindowId, button: PointerButton, pressed: bool) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerButton {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            button,
            pressed,
        },
    }
}

fn wheel(id: WindowId, delta_x: f32, delta_y: f32) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::PointerWheel {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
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

fn text(id: WindowId, event: WindowTextEvent) -> WindowEvent {
    WindowEvent {
        id,
        kind: WindowEventKind::Text(event),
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

/// Fold backend events into per-window frames, then adapt one window's text the
/// way the frame boundary does for the primary window.
fn adapt_text(window: WindowId, events: &[WindowEvent]) -> Vec<TextInputEvent> {
    adapt_text_requested(window, true, events)
}

/// [`adapt_text`] for a window whose text-input request is `text_input_enabled`.
fn adapt_text_requested(window: WindowId, text_input_enabled: bool, events: &[WindowEvent]) -> Vec<TextInputEvent> {
    let mut adapted = Vec::new();
    if let Some(frame) = frames_with(events).get(window) {
        adapt_gameplay_text(frame, text_input_enabled, |event| adapted.push(event));
    }
    adapted
}

/// Fold backend events into per-window frames, then adapt one window's frame
/// the way the frame boundary does for the primary window.
fn adapt(window: WindowId, events: &[WindowEvent]) -> Vec<(String, InputValue)> {
    let mut adapted = Vec::new();
    if let Some(frame) = frames_with(events).get(window) {
        adapt_gameplay_input(frame, |event| {
            adapted.push((event.control_path.into_owned(), event.value));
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
            button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
            key(PRIMARY_WINDOW_ID, "Keyboard/Space", true),
        ],
    );

    assert_eq!(
        adapted,
        vec![
            (
                "Mouse/Position".to_string(),
                InputValue::Vector2(Vector2::new(40.0, 60.0))
            ),
            ("Mouse/LeftButton".to_string(), InputValue::Button(true)),
            ("Keyboard/Space".to_string(), InputValue::Button(true)),
        ]
    );
}

#[test]
fn a_press_and_release_inside_one_frame_stays_two_edges_in_order() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            button(PRIMARY_WINDOW_ID, PointerButton::Right, true),
            button(PRIMARY_WINDOW_ID, PointerButton::Right, false),
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", false),
        ],
    );

    assert_eq!(
        adapted,
        vec![
            ("Mouse/RightButton".to_string(), InputValue::Button(true)),
            ("Mouse/RightButton".to_string(), InputValue::Button(false)),
            ("Keyboard/KeyA".to_string(), InputValue::Button(true)),
            ("Keyboard/KeyA".to_string(), InputValue::Button(false)),
        ]
    );
}

#[test]
fn a_held_key_reaches_gameplay_as_one_press() {
    // The platform's auto-repeat reports the held key going down again;
    // gameplay reads edges, and a repeat is none.
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
            key(PRIMARY_WINDOW_ID, "Keyboard/KeyA", true),
        ],
    );

    assert_eq!(adapted, vec![("Keyboard/KeyA".to_string(), InputValue::Button(true))]);
}

#[test]
fn wheel_reaches_gameplay_as_one_accumulated_scroll_delta() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[wheel(PRIMARY_WINDOW_ID, 0.0, 1.5), wheel(PRIMARY_WINDOW_ID, 0.0, 2.5)],
    );

    assert_eq!(
        adapted,
        vec![(
            "Mouse/ScrollDelta".to_string(),
            InputValue::Vector2(Vector2::new(0.0, 4.0))
        )]
    );
}

#[test]
fn a_still_frame_adapts_to_nothing() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.ingest(&moved(PRIMARY_WINDOW_ID, 3.0, 4.0));
    frames.ingest(&button(PRIMARY_WINDOW_ID, PointerButton::Left, true));

    // Next frame: nothing new was reported, so the held state repeats no events.
    frames.begin_frame();
    let mut adapted = Vec::new();
    adapt_gameplay_input(frames.get(PRIMARY_WINDOW_ID).expect("primary frame"), |event| {
        adapted.push(event.control_path)
    });
    assert!(adapted.is_empty());
}

#[test]
fn only_the_primary_windows_facts_reach_gameplay() {
    let events = [
        moved(SECONDARY, 11.0, 12.0),
        button(SECONDARY, PointerButton::Left, true),
        key(SECONDARY, "Keyboard/Escape", true),
        wheel(SECONDARY, 0.0, 1.0),
    ];

    assert!(adapt(PRIMARY_WINDOW_ID, &events).is_empty());
    assert_eq!(adapt(SECONDARY, &events).len(), 4);
}

#[test]
fn focus_loss_releases_held_keys_and_leaves_the_pointer_press_to_its_release() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.ingest(&key(PRIMARY_WINDOW_ID, "Keyboard/KeyW", true));
    frames.ingest(&button(PRIMARY_WINDOW_ID, PointerButton::Left, true));

    frames.begin_frame();
    frames.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Focused(false),
    });

    let adapted = |frames: &WindowInputFrames| {
        let mut adapted = Vec::new();
        adapt_gameplay_input(frames.get(PRIMARY_WINDOW_ID).expect("primary frame"), |event| {
            adapted.push((event.control_path.into_owned(), event.value))
        });
        adapted
    };
    assert_eq!(
        adapted(&frames),
        vec![("Keyboard/KeyW".to_string(), InputValue::Button(false))]
    );

    // The platform keeps following the pointer that pressed in the window and
    // reports its release there.
    frames.begin_frame();
    frames.ingest(&button(PRIMARY_WINDOW_ID, PointerButton::Left, false));
    assert_eq!(
        adapted(&frames),
        vec![("Mouse/LeftButton".to_string(), InputValue::Button(false))]
    );
}

#[test]
fn buttons_without_a_gameplay_control_are_dropped() {
    let adapted = adapt(
        PRIMARY_WINDOW_ID,
        &[
            button(PRIMARY_WINDOW_ID, PointerButton::Other, true),
            button(PRIMARY_WINDOW_ID, PointerButton::Middle, true),
        ],
    );

    assert_eq!(
        adapted,
        vec![("Mouse/MiddleButton".to_string(), InputValue::Button(true))]
    );
}

#[test]
fn adapted_events_carry_the_raw_input_device() {
    let mut frames = WindowInputFrames::default();
    frames.begin_frame();
    frames.ingest(&moved(PRIMARY_WINDOW_ID, 1.0, 2.0));

    let mut devices = Vec::new();
    adapt_gameplay_input(frames.get(PRIMARY_WINDOW_ID).expect("primary frame"), |event| {
        devices.push(event.device_id)
    });
    assert_eq!(devices, vec![InputDeviceId(0)]);
}

#[test]
fn primary_text_reaches_gameplay_in_the_order_the_platform_reported_it() {
    let adapted = adapt_text(
        PRIMARY_WINDOW_ID,
        &[
            text(PRIMARY_WINDOW_ID, WindowTextEvent::CompositionStarted),
            text(
                PRIMARY_WINDOW_ID,
                WindowTextEvent::CompositionUpdated {
                    text: "ni".to_owned(),
                    selection: Some((2, 2)),
                },
            ),
            text(PRIMARY_WINDOW_ID, WindowTextEvent::Committed("\u{65e5}".to_owned())),
            text(PRIMARY_WINDOW_ID, WindowTextEvent::CompositionEnded),
        ],
    );

    assert_eq!(
        adapted,
        vec![
            TextInputEvent::CompositionEnabled,
            TextInputEvent::Preedit {
                text: "ni".to_owned(),
                selection: Some((2, 2)),
            },
            TextInputEvent::Commit("\u{65e5}".to_owned()),
            TextInputEvent::CompositionDisabled,
        ]
    );
}

#[test]
fn text_reported_for_another_window_never_reaches_gameplay() {
    let adapted = adapt_text(
        PRIMARY_WINDOW_ID,
        &[
            text(SECONDARY, WindowTextEvent::CompositionStarted),
            text(SECONDARY, WindowTextEvent::Committed("b".to_owned())),
        ],
    );

    assert!(adapted.is_empty());
}

#[test]
fn text_committed_before_the_window_asks_for_text_stays_in_its_frame_but_not_gameplay() {
    // A press focuses a field, and the window asks for text only from the next
    // frame; the keys typed in between are still the window's text.
    let events = [
        button(PRIMARY_WINDOW_ID, PointerButton::Left, true),
        text(PRIMARY_WINDOW_ID, WindowTextEvent::Committed("7".to_owned())),
    ];
    let frames = frames_with(&events);
    assert_eq!(
        frames.get(PRIMARY_WINDOW_ID).map(|frame| frame.committed_text()),
        Some("7"),
        "the UI reads the text after the press that focused its field"
    );
    assert!(
        adapt_text_requested(PRIMARY_WINDOW_ID, false, &events).is_empty(),
        "gameplay hears no text while the window asks for none"
    );
    assert_eq!(
        adapt_text_requested(PRIMARY_WINDOW_ID, true, &events),
        vec![TextInputEvent::Commit("7".to_owned())]
    );
}

#[test]
fn losing_focus_closes_the_composition_for_gameplay_too() {
    let adapted = adapt_text(
        PRIMARY_WINDOW_ID,
        &[
            text(PRIMARY_WINDOW_ID, WindowTextEvent::CompositionStarted),
            text(
                PRIMARY_WINDOW_ID,
                WindowTextEvent::CompositionUpdated {
                    text: "ni".to_owned(),
                    selection: None,
                },
            ),
            focus(PRIMARY_WINDOW_ID, false),
        ],
    );

    assert_eq!(adapted.last(), Some(&TextInputEvent::CompositionDisabled));
}

const CARET: Rect = Rect::new(120.0, 48.0, 2.0, 18.0);

#[test]
fn a_focused_text_window_opens_its_ime_at_the_candidate_rectangle() {
    assert_eq!(
        text_capture_for(true, true, Some(CARET), false),
        WindowTextCapture {
            ime_allowed: true,
            candidate_area: Some(CARET),
            soft_keyboard_shown: false,
        }
    );
    assert_eq!(
        text_capture_for(true, true, None, false),
        WindowTextCapture {
            ime_allowed: true,
            candidate_area: None,
            soft_keyboard_shown: false,
        }
    );
}

#[test]
fn an_unfocused_window_captures_no_text_and_shows_no_candidate_window() {
    assert_eq!(
        text_capture_for(false, true, Some(CARET), false),
        WindowTextCapture::default()
    );
}

#[test]
fn a_window_that_asked_for_no_text_input_captures_none() {
    assert_eq!(
        text_capture_for(true, false, Some(CARET), false),
        WindowTextCapture::default()
    );
}

#[test]
fn a_soft_keyboard_shows_exactly_while_its_window_captures_text() {
    assert_eq!(
        text_capture_for(true, true, Some(CARET), true),
        WindowTextCapture {
            ime_allowed: true,
            candidate_area: Some(CARET),
            soft_keyboard_shown: true,
        }
    );
    assert!(!text_capture_for(false, true, Some(CARET), true).soft_keyboard_shown);
    assert!(!text_capture_for(true, false, None, true).soft_keyboard_shown);
}

/// A backend whose update does what a press on a text field does to the
/// window: the UI asks for text input there and for the text cursor.
#[derive(Default)]
struct PressOnField {
    commands: acacia_window::WindowCommands,
    text_input_enabled: bool,
    ime_allowed: bool,
    cursor: acacia_window::CursorIcon,
    steps: Vec<&'static str>,
}

impl PressOnField {
    /// Whether the window still holds work only another frame would carry
    /// out.
    fn has_frame_work(&self) -> bool {
        !self.commands.queue.is_empty()
    }
}

impl FrameSteps for PressOnField {
    type Drawn = ();

    fn update(&mut self) -> bool {
        self.steps.push("update");
        self.commands.set_text_input_enabled_for(PRIMARY_WINDOW_ID, true);
        self.commands
            .set_cursor_icon_for(PRIMARY_WINDOW_ID, acacia_window::CursorIcon::Text);
        true
    }

    fn draw(&mut self) {
        self.steps.push("draw");
    }

    fn present(&mut self, (): ()) -> bool {
        self.steps.push("present");
        true
    }

    fn apply_window_work(&mut self) {
        self.steps.push("window work");
        for command in self.commands.queue.drain(..) {
            match command {
                acacia_window::WindowCommand::SetTextInputEnabled { enabled, .. } => {
                    self.text_input_enabled = enabled;
                }
                acacia_window::WindowCommand::SetCursorIcon { icon, .. } => self.cursor = icon,
                _ => {}
            }
        }
        self.ime_allowed = text_capture_for(true, self.text_input_enabled, None, false).ime_allowed;
    }
}

#[test]
fn window_commands_apply_without_a_second_frame() {
    let mut window = PressOnField::default();
    assert!(run_frame_steps(&mut window, true));
    assert!(
        window.ime_allowed,
        "the field the press focused has the platform capturing text after one frame"
    );
    assert_eq!(
        window.cursor,
        acacia_window::CursorIcon::Text,
        "and the window shows the cursor the press asked for"
    );
    assert!(!window.has_frame_work(), "nothing waits for a second frame");
    assert_eq!(
        window.steps,
        ["update", "draw", "present", "window work"],
        "the window work comes after present, so no resize lands between layout and render"
    );
}

#[test]
fn device_motion_produces_mouse_delta_while_locked() {
    let state = acacia_window::WindowState {
        focused: true,
        cursor_grab: acacia_core::CursorLockMode::Locked,
        ..Default::default()
    };
    let motion = winit::event::DeviceEvent::MouseMotion { delta: (3.5, -2.0) };
    let event = adapt_device_motion(&motion, state.focused).expect("raw motion reaches gameplay while locked");
    assert_eq!(event.device_id, InputDeviceId(1));
    assert_eq!(event.control_path, "Mouse/Delta");
    assert_eq!(event.value, InputValue::Vector2(Vector2::new(3.5, -2.0)));
    assert!(adapt_device_motion(&motion, false).is_none());
    assert!(
        adapt_device_motion(
            &winit::event::DeviceEvent::MouseWheel {
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
            },
            true
        )
        .is_none()
    );
}

/// Raw motion has no window of its own. It goes to the window with focus, as
/// the pointer's other input does, and only while that window holds its
/// cursor: a free cursor reports its movement as positions.
#[test]
fn device_motion_reaches_the_focused_window_while_it_holds_the_cursor() {
    let mut windows = acacia_window::Windows::default();
    windows.insert(acacia_window::WindowState {
        id: SECONDARY,
        focused: true,
        cursor_grab: acacia_core::CursorLockMode::Locked,
        ..Default::default()
    });
    let motion = winit::event::DeviceEvent::MouseMotion { delta: (3.5, -2.0) };
    assert_eq!(
        motion_window_event(&motion, &windows),
        Some(WindowEvent {
            id: SECONDARY,
            kind: WindowEventKind::MouseMotion {
                delta_x: 3.5,
                delta_y: -2.0,
            },
        }),
        "the focused window holding its cursor takes the motion"
    );

    windows.get_mut(SECONDARY).unwrap().cursor_grab = acacia_core::CursorLockMode::None;
    assert_eq!(
        motion_window_event(&motion, &windows),
        None,
        "a free cursor moves by its positions"
    );

    let focused = windows.get_mut(SECONDARY).unwrap();
    focused.cursor_grab = acacia_core::CursorLockMode::Confined;
    focused.focused = false;
    assert_eq!(
        motion_window_event(&motion, &windows),
        None,
        "a window without focus takes none"
    );

    windows.get_mut(SECONDARY).unwrap().focused = true;
    assert_eq!(
        motion_window_event(
            &winit::event::DeviceEvent::MouseWheel {
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
            },
            &windows
        ),
        None
    );
}

#[test]
fn back_button_produces_mouse_button4() {
    for (native, path) in [
        (winit::event::MouseButton::Back, "Mouse/Button4"),
        (winit::event::MouseButton::Forward, "Mouse/Button5"),
    ] {
        let button_kind = mouse_button(native);
        assert_eq!(
            adapt(
                PRIMARY_WINDOW_ID,
                &[
                    button(PRIMARY_WINDOW_ID, button_kind, true),
                    button(PRIMARY_WINDOW_ID, button_kind, false),
                ]
            ),
            vec![
                (path.to_string(), InputValue::Button(true)),
                (path.to_string(), InputValue::Button(false))
            ]
        );
    }
}
