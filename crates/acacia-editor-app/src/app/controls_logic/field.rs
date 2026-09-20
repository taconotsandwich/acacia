use acacia_ui_controls::field::{FieldContext, FieldEdit, FieldEvent};

pub(super) fn transition(
    state: crate::FieldEditState,
    event: crate::FieldEditEvent,
    context: crate::FieldEditContext,
) -> crate::FieldEditResult {
    let mut state = FieldEdit {
        dirty: state.dirty,
        target: state.target.to_string(),
        observed_text: state.observed_text.to_string(),
        observed_target: state.observed_target.to_string(),
    };
    let event = match event {
        crate::FieldEditEvent::Focus => FieldEvent::Focus,
        crate::FieldEditEvent::Edit => FieldEvent::Edit,
        crate::FieldEditEvent::Change => FieldEvent::Change,
        crate::FieldEditEvent::Accept => FieldEvent::Accept,
        crate::FieldEditEvent::Blur => FieldEvent::Blur,
        crate::FieldEditEvent::Cancel => FieldEvent::Cancel,
        crate::FieldEditEvent::Accepted => FieldEvent::Accepted,
        crate::FieldEditEvent::Rejected => FieldEvent::Rejected,
    };
    let result = state.transition(
        event,
        &FieldContext {
            text: &context.text,
            bound: &context.bound,
            target: &context.target,
            focused: context.focused,
            commit_on_blur: context.commit_on_blur,
            clear_on_accept: context.clear_on_accept,
            rejected: context.rejected,
        },
    );
    crate::FieldEditResult {
        state: crate::FieldEditState {
            dirty: state.dirty,
            target: state.target.into(),
            observed_text: state.observed_text.into(),
            observed_target: state.observed_target.into(),
        },
        edited: result.edited,
        commit: result.commit,
        replace: result.replacement.is_some(),
        text: result.replacement.unwrap_or_default().into(),
    }
}
