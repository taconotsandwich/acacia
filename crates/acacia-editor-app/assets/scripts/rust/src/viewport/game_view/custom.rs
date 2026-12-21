use acacia_editor::presentation::{GameViewSettings, GameViewSize};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UIEvent, UIPropertyId};
use acacia_ui_mount::dom::{Document, UICollectionRow};
use acacia_ui_mount::engine::show_popover_at;

use crate::{
    presentation::{flag, text},
    ui_event,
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
        event: &UIEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if event.authored_id() == "game-custom-popup" && ui_event::is_popup_close(event) {
            self.draft = None;
            self.shown = false;
            return Some(Ok(()));
        }
        let draft = self.draft.as_mut()?;
        match (event.authored_id(), event.event_type()) {
            ("game-custom-label" | "game-custom-width" | "game-custom-height", "input")
                if event.subject() == UIPropertyId::TEXT.value() =>
            {
                let value = ui_event::text(event)?.to_owned();
                match event.authored_id() {
                    "game-custom-label" => draft.label = value,
                    "game-custom-width" => draft.width = value,
                    _ => draft.height = value,
                }
                draft.error.clear();
            }
            ("game-custom-aspect", "change") if event.changed() == Some(UIPropertyId::VALUE) => {
                draft.aspect = ui_event::boolean(event)?;
                draft.error.clear();
            }
            ("game-custom-cancel", "command") | (_, "cancel") => self.draft = None,
            ("game-custom-save", "command") | ("game-custom-height", "submit") => {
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

    pub fn publish(&mut self, doc: &Document<'_>) {
        let Some(popup) = doc.get_element_by_id("game-custom-popup") else {
            return;
        };
        let Some(draft) = &self.draft else {
            if self.shown {
                let _ = popup.close();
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
            text(doc, &format!("game-custom-{name}"), value);
        }
        flag(doc, "game-custom-aspect", draft.aspect);
        text(
            doc,
            "game-custom-kind",
            if draft.aspect {
                "Aspect ratio"
            } else {
                "Fixed resolution"
            },
        );
        if !self.shown {
            let _ = show_popover_at(&popup, doc.get_element_by_id("game-profile").map(|el| el.entity()));
            if let Some(field) = doc.get_element_by_id("game-custom-label") {
                let _ = field.focus();
            }
            self.shown = true;
        }
    }
}

pub(super) fn menu_rows(view: &GameViewSettings) -> Vec<UICollectionRow> {
    let custom = view.custom_entry(view.profile_index).is_some();
    [
        ("add", "Add custom size...", true),
        ("edit", "Edit selected size...", custom),
        ("remove", "Remove selected size", custom),
    ]
    .into_iter()
    .map(|(key, label, enabled)| {
        UICollectionRow::new(key)
            .text("label", label)
            .text("state", "")
            .flag("enabled", enabled)
    })
    .collect()
}
