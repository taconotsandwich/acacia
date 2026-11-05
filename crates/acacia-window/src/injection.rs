use acacia_input::injection::PendingInputEvent;

pub fn window_events(
    window: crate::WindowId,
    events: &[PendingInputEvent],
) -> impl Iterator<Item = crate::WindowEvent> + '_ {
    use crate::{
        WindowEvent, WindowEventKind, WindowPointerId, WindowPointerKind, WindowTextEvent,
        WindowWheelPhase, WindowWheelUnit,
    };
    events.iter().filter_map(move |event| {
        let kind = match event {
            PendingInputEvent::Key { name, pressed } => WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{name}"),
                pressed: *pressed,
            },
            PendingInputEvent::Text(text) => {
                WindowEventKind::Text(WindowTextEvent::Committed(text.clone()))
            }
            PendingInputEvent::CompositionStarted => {
                WindowEventKind::Text(WindowTextEvent::CompositionStarted)
            }
            PendingInputEvent::CompositionUpdated { text, selection } => {
                WindowEventKind::Text(WindowTextEvent::CompositionUpdated {
                    text: text.clone(),
                    selection: *selection,
                })
            }
            PendingInputEvent::CompositionEnded => {
                WindowEventKind::Text(WindowTextEvent::CompositionEnded)
            }
            PendingInputEvent::Pointer(position) => WindowEventKind::PointerMoved {
                pointer: WindowPointerId::MOUSE,
                kind: WindowPointerKind::Mouse,
                x: position[0],
                y: position[1],
                pressure: None,
            },
            PendingInputEvent::MouseButton { name, pressed } => WindowEventKind::PointerButton {
                pointer: WindowPointerId::MOUSE,
                kind: WindowPointerKind::Mouse,
                button: crate::WindowMouseButton::from_control_name(name)?,
                pressed: *pressed,
            },
            PendingInputEvent::Wheel(delta) => WindowEventKind::PointerWheel {
                pointer: WindowPointerId::MOUSE,
                kind: WindowPointerKind::Mouse,
                unit: WindowWheelUnit::Lines,
                phase: WindowWheelPhase::Moved,
                delta_x: delta[0],
                delta_y: delta[1],
            },
            PendingInputEvent::Motion(delta) => WindowEventKind::MouseMotion {
                delta_x: delta[0],
                delta_y: delta[1],
            },
            PendingInputEvent::GamepadButton { .. } | PendingInputEvent::GamepadAxis { .. } => {
                return None;
            }
        };
        Some(WindowEvent { id: window, kind })
    })
}

#[cfg(test)]
#[path = "tests/injection/mod.rs"]
mod tests;
