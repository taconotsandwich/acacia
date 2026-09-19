use acacia_ui_controls::pointer::{Effect, Event, Phase, PointerGesture, Policy};

pub(super) fn transition(
    state: crate::PointerGestureState,
    event: crate::PointerGestureEvent,
    target: slint::SharedString,
    x: f32,
    y: f32,
    enabled: bool,
    dock: bool,
) -> crate::PointerGestureResult {
    let mut gesture = PointerGesture {
        phase: match state.phase {
            1 => Phase::Pressed,
            2 => Phase::Dragging,
            _ => Phase::Idle,
        },
        target: state.target.to_string(),
        origin: [state.origin_x, state.origin_y],
    };
    let event = match event {
        crate::PointerGestureEvent::Press => Event::Press,
        crate::PointerGestureEvent::Move => Event::Move,
        crate::PointerGestureEvent::Release => Event::Release,
        _ => Event::Cancel,
    };
    let effect = gesture.transition(
        event,
        &target,
        [x, y],
        enabled,
        if dock { Policy::DOCK } else { Policy::TREE },
    );
    crate::PointerGestureResult {
        state: crate::PointerGestureState {
            phase: match gesture.phase {
                Phase::Idle => 0,
                Phase::Pressed => 1,
                Phase::Dragging => 2,
            },
            target: gesture.target.into(),
            origin_x: gesture.origin[0],
            origin_y: gesture.origin[1],
        },
        effect: match effect {
            Effect::None => crate::PointerGestureEffect::None,
            Effect::Start => crate::PointerGestureEffect::Start,
            Effect::Move => crate::PointerGestureEffect::Move,
            Effect::Click => crate::PointerGestureEffect::Click,
            Effect::Drop => crate::PointerGestureEffect::Drop,
            Effect::Cancel => crate::PointerGestureEffect::Cancel,
        },
    }
}
