use acacia_ui_controls::choice::{ChoiceEvent, ChoiceSession};

pub(super) fn transition(
    state: crate::ChoiceState,
    event: crate::ChoiceEvent,
    target: slint::SharedString,
    enabled: bool,
) -> crate::ChoiceResult {
    let mut state = ChoiceSession {
        active: state.active,
        target: state.target.to_string(),
    };
    let event = match event {
        crate::ChoiceEvent::Open => ChoiceEvent::Open,
        crate::ChoiceEvent::Choose => ChoiceEvent::Choose,
        crate::ChoiceEvent::Toggle => ChoiceEvent::Toggle,
        crate::ChoiceEvent::Cancel => ChoiceEvent::Cancel,
    };
    let accepted = state.transition(event, &target, enabled);
    crate::ChoiceResult {
        state: crate::ChoiceState {
            active: state.active,
            target: state.target.into(),
        },
        accepted,
    }
}
