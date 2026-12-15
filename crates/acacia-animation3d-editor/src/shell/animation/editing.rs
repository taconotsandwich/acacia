use crate::session::{AnimationEditing, AnimationKeys, SpriteFrames, SpritePreviewing};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_editor_ui::shell_field::{ShellFieldDraft, ShellFieldOutcome, ShellFieldSession};
use acacia_ui_api::{UiDocumentInstanceId, UiEventId, UiEventPhase, UiPropertyId};
use acacia_ui_controls::field::FieldEvent;
use acacia_ui_script::{UiActionEvent, UiPresentationCommands};

use acacia_editor_ui::presentation::{flag, text};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    SampleRate,
    Duration,
    KeyTime,
    KeyValue,
    RepeatCount,
    PreviewSpeed,
}

impl Kind {
    fn from_id(id: &str) -> Option<Self> {
        match id {
            "animation-sample-rate" => Some(Self::SampleRate),
            "animation-key-duration" => Some(Self::Duration),
            "animation-key-time-input" => Some(Self::KeyTime),
            "animation-key-value-input" => Some(Self::KeyValue),
            "animation-repeat-count" => Some(Self::RepeatCount),
            "animation-preview-speed" => Some(Self::PreviewSpeed),
            _ => None,
        }
    }

    fn field(self, snapshot: &EditorPanelSnapshot) -> Field {
        let selection = &snapshot.animation_selection;
        match self {
            Self::SampleRate => Field {
                stamp: selection.sample_rate_stamp.clone(),
                value: snapshot
                    .animation_panel
                    .as_ref()
                    .map_or(0.0, |view| view.sample_rate)
                    .to_string(),
                editable: selection.sample_rate_editable,
            },
            Self::Duration => Field {
                stamp: selection.duration_stamp.clone(),
                value: selection.selected.as_ref().map_or(0.0, |key| key.duration).to_string(),
                editable: selection.key_duration_editable,
            },
            Self::KeyTime => Field {
                stamp: selection.duration_stamp.clone(),
                value: selection.selected.as_ref().map_or(0.0, |key| key.time).to_string(),
                editable: selection.keys_editable,
            },
            Self::KeyValue => Field {
                stamp: selection.duration_stamp.clone(),
                value: selection
                    .selected
                    .as_ref()
                    .map_or_else(String::new, |key| key.value.clone()),
                editable: selection.keys_editable,
            },
            Self::RepeatCount => Field {
                stamp: selection.clip_stamp.clone(),
                value: snapshot
                    .animation_panel
                    .as_ref()
                    .map_or(String::new(), |view| view.repeat_count.clone()),
                editable: selection.clip_editable,
            },
            Self::PreviewSpeed => {
                let preview = snapshot.animation_preview.as_ref();
                Field {
                    stamp: selection.context.clone(),
                    value: preview.map_or(1.0, |preview| preview.speed).to_string(),
                    editable: preview.is_some_and(|preview| preview.playable),
                }
            }
        }
    }
}

struct Field {
    stamp: String,
    value: String,
    editable: bool,
}

#[derive(Clone)]
struct Target {
    kind: Kind,
    stamp: String,
}

#[derive(Clone, Default)]
pub(super) struct Editing {
    fields: ShellFieldSession<Target>,
}

impl Editing {
    pub(super) fn cancel(&mut self, snapshot: &EditorPanelSnapshot) -> bool {
        self.fields.cancel_with(|target| target.kind.field(snapshot).value)
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
    ) {
        if self.fields.draft.as_ref().is_some_and(|draft| {
            let field = draft.target.kind.field(snapshot);
            !field.editable || field.stamp != draft.target.stamp
        }) {
            self.cancel(snapshot);
        }
        for (id, kind) in [
            ("animation-sample-rate", Kind::SampleRate),
            ("animation-key-duration", Kind::Duration),
            ("animation-key-time-input", Kind::KeyTime),
            ("animation-key-value-input", Kind::KeyValue),
            ("animation-repeat-count", Kind::RepeatCount),
            ("animation-preview-speed", Kind::PreviewSpeed),
        ] {
            let field = kind.field(snapshot);
            let value = self
                .fields
                .draft
                .as_ref()
                .filter(|draft| draft.target.kind == kind)
                .map_or(field.value.as_str(), |draft| draft.value.as_str());
            text(commands, document, id, value);
            flag(commands, document, &format!("{id}-editable"), field.editable);
        }
        self.fields.publish(commands);
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        let kind = Kind::from_id(event.authored_id())?;
        let field = kind.field(&session.read().snapshot);
        if event.what() == (UiEventId::Focus, UiEventPhase::Start)
            || (event.what() == (UiEventId::Input, UiEventPhase::End) && event.subject() == UiPropertyId::TEXT.value())
        {
            if !field.editable {
                return Some(Ok(()));
            }
            let target = Target {
                kind,
                stamp: field.stamp,
            };
            let draft = self
                .fields
                .draft
                .get_or_insert_with(|| ShellFieldDraft::new(event.source(), target, field.value.clone(), field.value));
            if draft.source != event.source() {
                return Some(Ok(()));
            }
            let next = if event.what() == (UiEventId::Focus, UiEventPhase::Start) {
                FieldEvent::Focus
            } else {
                draft.value = event.text()?.to_owned();
                FieldEvent::Edit
            };
            let stamp = draft.target.stamp.clone();
            draft.transition(&stamp, true, next);
            return Some(Ok(()));
        }
        let draft = match self.fields.finish_event(event, |target| target.stamp.clone())? {
            ShellFieldOutcome::Handled => return Some(Ok(())),
            ShellFieldOutcome::Commit(draft) => draft,
        };
        let stamp = draft.target.stamp;
        let value = draft.value;
        let result = session.command(move |session| match kind {
            Kind::SampleRate => session.edit_animation_sample_rate(&stamp, &value),
            Kind::Duration => session.edit_animation_key_duration(&stamp, &value),
            Kind::KeyTime => session.edit_animation_key_time(&stamp, &value),
            Kind::KeyValue => session.edit_animation_key_value(&stamp, &value),
            Kind::RepeatCount => session.edit_animation_repeat_count(&stamp, &value),
            Kind::PreviewSpeed => session.set_animation_preview_speed(&stamp, &value),
        })?;
        let result = acacia_editor_ui::actions::result(result);
        if result.is_err() {
            self.fields
                .replacements
                .push((event.source(), kind.field(&session.read().snapshot).value));
        }
        Some(result)
    }
}
