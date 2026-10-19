//! A text field's unsaved edit in the inspector, and its commit.

use acacia_editor::session::InspectorFieldEdit;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_controls::field::{FieldContext, FieldEdit, FieldEvent};

use crate::actions;

#[derive(Clone)]
pub(super) enum Edit {
    Name(String),
    Labels(String),
    Field {
        stamp: String,
        channel: Option<usize>,
    },
}

#[derive(Clone)]
pub(super) struct Draft {
    pub(super) edit: Edit,
    pub(super) value: String,
    pub(super) bound: String,
    state: FieldEdit,
}

impl Draft {
    pub(super) fn new(edit: Edit, value: String, bound: String) -> Self {
        let mut draft = Self {
            edit,
            value,
            bound,
            state: FieldEdit::default(),
        };
        draft.transition(FieldEvent::Edit);
        draft
    }

    pub(super) fn transition(
        &mut self,
        event: FieldEvent,
    ) -> acacia_ui_controls::field::FieldEffect {
        let target = match &self.edit {
            Edit::Name(stamp) | Edit::Labels(stamp) | Edit::Field { stamp, .. } => stamp,
        };
        self.state.transition(
            event,
            &FieldContext {
                text: &self.value,
                bound: &self.bound,
                target,
                focused: event != FieldEvent::Blur,
                commit_on_blur: true,
                clear_on_accept: false,
                rejected: false,
            },
        )
    }
}

pub(super) fn commit(session: &SessionHandle, draft: Draft) -> Result<(), String> {
    session
        .command(move |session| {
            let stamp = match &draft.edit {
                Edit::Name(stamp) | Edit::Labels(stamp) | Edit::Field { stamp, .. } => stamp,
            };
            let result = match &draft.edit {
                Edit::Name(stamp) => session.rename_inspector_target(stamp, &draft.value),
                Edit::Labels(stamp) => session.set_inspector_asset_labels(stamp, &draft.value),
                Edit::Field {
                    stamp,
                    channel: None,
                } => session.edit_inspector_field(stamp, InspectorFieldEdit::Value(&draft.value)),
                Edit::Field {
                    stamp,
                    channel: Some(index),
                } => session.edit_inspector_field(
                    stamp,
                    InspectorFieldEdit::Channel {
                        index: *index,
                        value: &draft.value,
                    },
                ),
            };
            session
                .presentation_mut()
                .inspector
                .field_feedback
                .record(stamp, &result);
            result
        })
        .map(actions::result)
        .unwrap_or_else(|| Err("Editor session has stopped.".to_owned()))
}
