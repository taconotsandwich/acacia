use acacia_ui_controls::value_edit::{ValueContext, ValueEdit, ValueEvent};
use acacia_ui_controls::StepOp;

pub(super) fn transition(
    state: crate::ValueEditState,
    event: crate::ValueEditEvent,
    context: crate::ValueEditContext,
    value: f32,
    text: slint::SharedString,
) -> crate::ValueEditResult {
    let mut state = ValueEdit {
        dragging: state.dragging,
        editing: state.editing,
        preview: state.preview,
        original: state.original,
        target: state.target.to_string(),
    };
    use crate::ValueEditEvent as Event;
    let event = match event {
        Event::Begin => ValueEvent::Begin(value),
        Event::Move => ValueEvent::Move(value),
        Event::Release => ValueEvent::Release,
        Event::Cancel => ValueEvent::Cancel,
        Event::OpenInput => ValueEvent::OpenInput,
        Event::Submit => ValueEvent::Submit(&text),
        Event::CloseInput => ValueEvent::CloseInput,
        Event::Increment => ValueEvent::Step(StepOp::Increment),
        Event::Decrement => ValueEvent::Step(StepOp::Decrement),
        Event::PageIncrement => ValueEvent::Step(StepOp::PageIncrement),
        Event::PageDecrement => ValueEvent::Step(StepOp::PageDecrement),
        Event::Home => ValueEvent::Step(StepOp::Home),
        Event::End => ValueEvent::Step(StepOp::End),
    };
    let effect = state.transition(
        event,
        &ValueContext {
            value: context.value,
            minimum: context.minimum,
            maximum: context.maximum,
            target: &context.target,
        },
    );
    crate::ValueEditResult {
        state: crate::ValueEditState {
            dragging: state.dragging,
            editing: state.editing,
            preview: state.preview,
            original: state.original,
            target: state.target.into(),
        },
        moved: effect.moved.is_some(),
        preview: effect.moved.unwrap_or_default(),
        commit: effect.commit.is_some(),
        value: effect.commit.unwrap_or_default(),
    }
}
