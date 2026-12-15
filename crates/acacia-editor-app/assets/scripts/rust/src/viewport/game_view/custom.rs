use acacia_editor::presentation::{GameViewSettings, GameViewSize};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiActionPayloadData, UiDocumentInstanceId, UiEventId, UiEventPhase, UiPropertyId, UiValueData};
use acacia_ui_script::{UiActionEvent, UiPresentationCommands};

use crate::{
    elements::Elements,
    presentation::{flag, text},
};

#[derive(Clone, Default)]
pub(super) struct CustomEditor {
    draft: Option<Draft>,
    shown: bool,
}

#[derive(Clone, Default)]
struct Draft {
    index: Option<i32>,
    label: String,
    width: String,
    height: String,
    aspect: bool,
    error: String,
}

impl CustomEditor {
    pub fn menu(&mut self, key: &str, session: &SessionHandle) -> Option<Result<(), crate::actions::ShellActionError>> {
        use crate::actions::ShellActionError;
        let view = session.read().snapshot.presentation.game_view.clone();
        let index = view.profile_index;
        match key {
            "add" => {
                self.draft = Some(Draft {
                    width: "640".into(),
                    height: "360".into(),
                    ..Draft::default()
                })
            }
            "edit" => {
                let entry = view.custom_entry(index)?;
                let (width, height, aspect) = match entry.size {
                    GameViewSize::Aspect { width, height } => (width, height, true),
                    GameViewSize::Fixed { width, height } => (width, height, false),
                    _ => return Some(Err(ShellActionError::refused("This Game View size cannot be edited"))),
                };
                self.draft = Some(Draft {
                    index: Some(index),
                    label: entry.label.clone(),
                    width: width.to_string(),
                    height: height.to_string(),
                    aspect,
                    error: String::new(),
                });
            }
            "remove" => {
                return Some(
                    session
                        .with_session(move |session| {
                            session
                                .remove_game_view_custom(index)
                                .map_err(ShellActionError::GameView)
                        })
                        .unwrap_or_else(|| Err(ShellActionError::refused("Editor session has stopped"))),
                );
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    pub fn handle(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if event.authored_id() == "game-custom-popup" && event.what() == (UiEventId::Popup, UiEventPhase::End) {
            self.draft = None;
            self.shown = false;
            return Some(Ok(()));
        }
        let draft = self.draft.as_mut()?;
        match (event.authored_id(), event.what()) {
            (
                "game-custom-label" | "game-custom-width" | "game-custom-height",
                (UiEventId::Input, UiEventPhase::End),
            ) if event.subject() == UiPropertyId::TEXT.value() => {
                let value = event.text()?.to_owned();
                match event.authored_id() {
                    "game-custom-label" => draft.label = value,
                    "game-custom-width" => draft.width = value,
                    _ => draft.height = value,
                }
                draft.error.clear();
            }
            ("game-custom-aspect", (UiEventId::Change, UiEventPhase::End))
                if event.changed() == Some(UiPropertyId::VALUE) =>
            {
                let Some(UiActionPayloadData::Value(value)) = event.payload() else {
                    return None;
                };
                let Ok(UiValueData::Boolean(value)) = value.data() else {
                    return None;
                };
                draft.aspect = value.get();
                draft.error.clear();
            }
            ("game-custom-cancel", (UiEventId::Command, UiEventPhase::End))
            | (_, (UiEventId::Submit, UiEventPhase::Cancel)) => self.draft = None,
            ("game-custom-save", (UiEventId::Command, UiEventPhase::End))
            | ("game-custom-height", (UiEventId::Submit, UiEventPhase::End)) => {
                let draft = draft.clone();
                let result = (|| {
                    let width = draft
                        .width
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| "Width must be a positive whole number".to_owned())?;
                    let height = draft
                        .height
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| "Height must be a positive whole number".to_owned())?;
                    let size = if draft.aspect {
                        GameViewSize::Aspect { width, height }
                    } else {
                        GameViewSize::Fixed { width, height }
                    };
                    session
                        .with_session(move |session| {
                            session
                                .upsert_game_view_custom(draft.index, &draft.label, size)
                                .map_err(|error| error.to_string())
                        })
                        .unwrap_or_else(|| Err("Editor session has stopped".into()))
                })();
                match result {
                    Ok(()) => self.draft = None,
                    Err(error) => self.draft.as_mut().unwrap().error = error,
                }
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        elements: &Elements,
    ) {
        let Some(popup) = elements.get("game-custom-popup") else {
            return;
        };
        let Some(draft) = &self.draft else {
            if self.shown {
                commands.close_popup(popup);
            }
            self.shown = false;
            return;
        };
        for (name, value) in [
            ("label", &draft.label),
            ("width", &draft.width),
            ("height", &draft.height),
            ("error", &draft.error),
        ] {
            text(commands, document, &format!("game-custom-{name}"), value);
        }
        flag(commands, document, "game-custom-aspect", draft.aspect);
        text(
            commands,
            document,
            "game-custom-kind",
            if draft.aspect {
                "Aspect ratio"
            } else {
                "Fixed resolution"
            },
        );
        if !self.shown {
            commands.open_popup(popup, elements.get("game-profile"));
            if let Some(field) = elements.get("game-custom-label") {
                commands.focus(field);
            }
            self.shown = true;
        }
    }
}

pub(super) fn menu_rows(view: &GameViewSettings) -> Vec<acacia_ui_script::UiCollectionRow> {
    let custom = view.custom_entry(view.profile_index).is_some();
    [
        ("add", "Add custom size...", true),
        ("edit", "Edit selected size...", custom),
        ("remove", "Remove selected size", custom),
    ]
    .into_iter()
    .map(|(key, label, enabled)| {
        acacia_ui_script::UiCollectionRow::new(key)
            .text("label", label)
            .text("state", "")
            .flag("enabled", enabled)
    })
    .collect()
}
