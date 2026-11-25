use acacia_animation3d_editor::session::{
    AnimationEditing, AnimationKeys, SpriteFrames, SpritePreviewing,
};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiPresentationCommands};
use acacia_ui_api::{UiDocumentInstanceId, UiElementId, UiEventId, UiEventPhase, UiPropertyId};
use acacia_ui_controls::field::{FieldContext, FieldEdit, FieldEvent};

use crate::presentation::{flag, text};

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
                value: selection
                    .selected
                    .as_ref()
                    .map_or(0.0, |key| key.duration)
                    .to_string(),
                editable: selection.key_duration_editable,
            },
            Self::KeyTime => Field {
                stamp: selection.duration_stamp.clone(),
                value: selection
                    .selected
                    .as_ref()
                    .map_or(0.0, |key| key.time)
                    .to_string(),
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
struct Draft {
    source: UiElementId,
    kind: Kind,
    value: String,
    bound: String,
    stamp: String,
    state: FieldEdit,
}

impl Draft {
    fn transition(&mut self, event: FieldEvent) -> acacia_ui_controls::field::FieldEffect {
        self.state.transition(
            event,
            &FieldContext {
                text: &self.value,
                bound: &self.bound,
                target: &self.stamp,
                focused: event != FieldEvent::Blur,
                commit_on_blur: true,
                clear_on_accept: false,
                rejected: false,
            },
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct Editing {
    draft: Option<Draft>,
    replacements: Vec<(UiElementId, String)>,
    clear_focus: Option<u64>,
}

impl Editing {
    pub(super) fn cancel(&mut self, snapshot: &EditorPanelSnapshot) -> bool {
        let Some(draft) = self.draft.take() else {
            return false;
        };
        self.replacements
            .push((draft.source, draft.kind.field(snapshot).value));
        true
    }

    pub(super) fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        snapshot: &EditorPanelSnapshot,
    ) {
        if self.draft.as_ref().is_some_and(|draft| {
            let field = draft.kind.field(snapshot);
            !field.editable || field.stamp != draft.stamp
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
                .draft
                .as_ref()
                .filter(|draft| draft.kind == kind)
                .map_or(field.value.as_str(), |draft| draft.value.as_str());
            text(commands, document, id, value);
            flag(
                commands,
                document,
                &format!("{id}-editable"),
                field.editable,
            );
        }
        for (element, value) in self.replacements.drain(..) {
            commands.declare_access(element);
            commands.set_text(element, &value);
            commands.release_access(element);
        }
        if let Some(window) = self.clear_focus.take() {
            commands.clear_focus(window);
        }
    }

    pub(super) fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let kind = Kind::from_id(event.authored_id())?;
        let field = kind.field(&session.read().snapshot);
        if event.what() == (UiEventId::Focus, UiEventPhase::Start)
            || event.changed() == Some(UiPropertyId::TEXT)
        {
            if !field.editable {
                return Some(Ok(()));
            }
            let draft = self.draft.get_or_insert_with(|| Draft {
                source: event.source(),
                kind,
                value: field.value.clone(),
                bound: field.value,
                stamp: field.stamp,
                state: FieldEdit::default(),
            });
            if draft.source != event.source() {
                return Some(Ok(()));
            }
            let next = if event.what() == (UiEventId::Focus, UiEventPhase::Start) {
                FieldEvent::Focus
            } else {
                draft.value = event.text()?.to_owned();
                FieldEvent::Edit
            };
            draft.transition(next);
            return Some(Ok(()));
        }
        if !self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.source == event.source())
        {
            return None;
        }
        let transition = match event.what() {
            (UiEventId::Submit, UiEventPhase::End) => FieldEvent::Accept,
            (UiEventId::Focus, UiEventPhase::End) => FieldEvent::Blur,
            (UiEventId::Submit, UiEventPhase::Cancel) => FieldEvent::Cancel,
            (UiEventId::Mount, UiEventPhase::End) => {
                self.draft = None;
                return Some(Ok(()));
            }
            _ => return None,
        };
        let mut draft = self.draft.take().unwrap();
        let dirty = draft.state.dirty;
        let effect = draft.transition(transition);
        if let Some(value) = effect.replacement {
            self.replacements.push((draft.source, value));
        }
        if transition == FieldEvent::Cancel {
            self.clear_focus = Some(event.window());
        }
        if !effect.commit || !dirty {
            return Some(Ok(()));
        }
        let result = session.command(move |session| match kind {
            Kind::SampleRate => session.edit_animation_sample_rate(&draft.stamp, &draft.value),
            Kind::Duration => session.edit_animation_key_duration(&draft.stamp, &draft.value),
            Kind::KeyTime => session.edit_animation_key_time(&draft.stamp, &draft.value),
            Kind::KeyValue => session.edit_animation_key_value(&draft.stamp, &draft.value),
            Kind::RepeatCount => session.edit_animation_repeat_count(&draft.stamp, &draft.value),
            Kind::PreviewSpeed => session.set_animation_preview_speed(&draft.stamp, &draft.value),
        })?;
        let result = crate::actions::result(result);
        if result.is_err() {
            self.replacements
                .push((event.source(), kind.field(&session.read().snapshot).value));
        }
        Some(result)
    }
}
