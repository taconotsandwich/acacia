//! What the media windows share: writing to their documents only what changed,
//! and the wiring of a button or a field.

use std::collections::HashMap;
use std::str::FromStr;

use acacia_editor_rs::ui::{UIDocumentInstanceId, UIEventId, UIEventPhase};
use acacia_editor_rs::{EditorGui, EditorGuiError, UIPresentationError};

use acacia_audio_session_editor::document::action_text;

/// What a window last wrote to its document.
#[derive(Default)]
pub(super) struct Bindings {
    instance: Option<UIDocumentInstanceId>,
    shown: HashMap<&'static str, String>,
}

impl Bindings {
    pub(super) fn show<W: 'static>(
        &mut self,
        gui: &EditorGui<W>,
        now: impl IntoIterator<Item = (&'static str, String)>,
    ) -> Result<(), UIPresentationError> {
        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        let Ok(Some(instance)) = presentation.document_instance() else {
            return Ok(());
        };
        if self.instance != Some(instance) {
            self.instance = Some(instance);
            self.shown.clear();
        }
        let mut changed = false;
        for (binding, value) in now {
            if self.shown.get(binding) != Some(&value) {
                changed |= presentation.set_binding(binding, value.as_str()).is_ok();
                self.shown.insert(binding, value);
            }
        }
        if changed {
            let _ = gui.request_repaint();
        }
        Ok(())
    }
}

pub(super) fn on_click<W: 'static>(
    gui: &EditorGui<W>,
    id: &'static str,
    run: impl Fn(&mut W) + 'static,
) -> Result<(), EditorGuiError> {
    gui.on_action(id, move |window, _, action| {
        if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
            run(window);
        }
        Ok(())
    })
}

/// Keep what is typed into the field `id` where `field` says, until it is used.
pub(super) fn on_field<W: 'static>(
    gui: &EditorGui<W>,
    id: &'static str,
    field: fn(&mut W) -> &mut String,
) -> Result<(), EditorGuiError> {
    gui.on_action(id, move |window, _, action| {
        if let Some(text) = action_text(&action)? {
            *field(window) = text;
        }
        Ok(())
    })
}

/// A number from a field, or `default` for a field left empty.
pub(super) fn number<T: FromStr>(text: &str, default: T) -> Result<T, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(default);
    }
    text.parse().map_err(|_| not_a_number(text))
}

pub(super) fn not_a_number(text: &str) -> String {
    format!("'{}' is not a number that fits here.", text.trim())
}

/// A number from a field, or none for a field left empty.
pub(super) fn optional<T: FromStr>(text: &str) -> Result<Option<T>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    text.trim().parse().map(Some).map_err(|_| not_a_number(text))
}

/// The one after `current`, which runs off the end into none.
pub(super) fn next<'a>(mut all: impl Iterator<Item = &'a String>, current: Option<&String>) -> Option<String> {
    match current {
        None => all.next().cloned(),
        Some(current) => all.find(|item| *item == current).and(all.next()).cloned(),
    }
}
