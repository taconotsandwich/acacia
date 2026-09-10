use crate::WindowInputFrames;
use acacia_input::injection::PendingInputEvent;

pub fn report_frame(frames: &mut WindowInputFrames, events: &[PendingInputEvent]) {
    frames.begin_frame();
    use crate::{
        WindowEvent, WindowEventKind, WindowPointerId, WindowPointerKind, WindowTextEvent,
        PRIMARY_WINDOW_ID,
    };
    for event in events {
        use acacia_input::injection::PendingInputEvent;
        let kind = match event {
            PendingInputEvent::Key { name, pressed } => WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{name}"),
                pressed: *pressed,
            },
            PendingInputEvent::Text(text) => {
                WindowEventKind::Text(WindowTextEvent::Committed(text.clone()))
            }
            PendingInputEvent::Pointer(position) => WindowEventKind::PointerMoved {
                pointer: WindowPointerId::MOUSE,
                kind: WindowPointerKind::Mouse,
                x: position[0],
                y: position[1],
                pressure: None,
            },
            PendingInputEvent::MouseButton { name, pressed } => {
                let Some(button) = crate::WindowMouseButton::from_control_name(name) else {
                    // Extra mouse buttons remain available through gameplay input.
                    // Window UI has no corresponding semantic button.
                    continue;
                };
                WindowEventKind::PointerButton {
                    pointer: WindowPointerId::MOUSE,
                    kind: WindowPointerKind::Mouse,
                    button,
                    pressed: *pressed,
                }
            }
            PendingInputEvent::Wheel(delta) => WindowEventKind::PointerWheel {
                pointer: WindowPointerId::MOUSE,
                kind: WindowPointerKind::Mouse,
                delta_x: delta[0],
                delta_y: delta[1],
            },
            PendingInputEvent::GamepadButton { .. } | PendingInputEvent::GamepadAxis { .. } => {
                continue
            }
        };
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WindowMouseButton, WindowPointerId, PRIMARY_WINDOW_ID};
    use acacia_input::injection::PendingInput;

    #[test]
    fn same_frame_click_and_key_tap_reach_window_consumers() {
        let mut pending = PendingInput::default();
        pending.queue_pointer([25.0, 40.0]);
        pending.queue_mouse_button("LeftButton", true);
        pending.queue_mouse_button("LeftButton", false);
        pending.queue_mouse_button("Button4", true);
        pending.queue_mouse_button("Button5", true);
        pending.queue_key("Space", true);
        pending.queue_key("Space", false);
        pending.queue_keyboard_text("hello");
        pending.queue_scroll([1.0, 2.0]);
        pending.queue_scroll([-0.5, 3.0]);
        let mut frames = WindowInputFrames::default();
        report_frame(&mut frames, pending.events());

        let frame = frames.get(PRIMARY_WINDOW_ID).unwrap();
        let pointer = frame.pointer(WindowPointerId::MOUSE).unwrap();
        assert_eq!(pointer.position(), [25.0, 40.0]);
        assert!(pointer.pressed_this_frame(WindowMouseButton::Left));
        assert!(pointer.released_this_frame(WindowMouseButton::Left));
        assert!(!pointer.is_held(WindowMouseButton::Left));
        assert_eq!(frame.key_transitions().len(), 2);
        assert!(frame.key_transitions()[0].pressed);
        assert!(!frame.key_transitions()[1].pressed);
        assert!(!frame.is_key_held("Keyboard/Space"));
        assert_eq!(frame.committed_text(), "hello");
        assert_eq!(frame.wheel(), [0.5, 5.0]);

        pending.finish_frame();
        report_frame(&mut frames, pending.events());
        let frame = frames.get(PRIMARY_WINDOW_ID).unwrap();
        assert!(frame.key_transitions().is_empty());
        assert!(frame.committed_text().is_empty());
        assert_eq!(frame.wheel(), [0.0, 0.0]);
        assert!(frame
            .pointer(WindowPointerId::MOUSE)
            .unwrap()
            .transitions()
            .is_empty());
        assert_eq!(frame.cursor_position(), Some([25.0, 40.0]));
    }
}
