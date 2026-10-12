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
#[path = "tests/injection/mod.rs"]
mod tests;
