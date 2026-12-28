//! What the launcher shows: every binding and collection the document reads,
//! built from the launcher state one region at a time.

use acacia_editor_protocol::startup::unix_now_ms;
use acacia_ui_api::{UIBindingId, UICollectionKey, UIValue};
use acacia_ui_mount::dom::{Document, UICollectionRow, UICollectionRows};

use crate::state::LauncherState;

mod inspector;
mod new_project;
pub(crate) mod notices;
mod progress;
mod projects;
mod rename_project;
mod settings;
mod top_bar;

#[derive(Default)]
pub struct View {
    text: Vec<(&'static str, String)>,
    flags: Vec<(&'static str, bool)>,
    numbers: Vec<(&'static str, f64)>,
    keys: Vec<(&'static str, &'static str)>,
    collections: Vec<(&'static str, Vec<UICollectionRow>)>,
}

impl View {
    pub fn from_state(state: &LauncherState) -> Self {
        let mut view = Self::default();
        view.text("status", state.status.clone());
        let now_ms = unix_now_ms();
        top_bar::show(&mut view, state);
        notices::show(&mut view, state);
        projects::show(&mut view, state, now_ms);
        inspector::show(&mut view, state);
        progress::show(&mut view, state, now_ms);
        new_project::show(&mut view, state);
        rename_project::show(&mut view, state);
        settings::show(&mut view, state);
        view
    }

    fn text(&mut self, name: &'static str, text: impl Into<String>) {
        self.text.push((name, text.into()));
    }

    fn flag(&mut self, name: &'static str, flag: bool) {
        self.flags.push((name, flag));
    }

    fn number(&mut self, name: &'static str, number: f64) {
        self.numbers.push((name, number));
    }

    fn key(&mut self, name: &'static str, key: &'static str) {
        self.keys.push((name, key));
    }

    fn rows(&mut self, name: &'static str, rows: Vec<UICollectionRow>) {
        self.collections.push((name, rows));
    }

    pub fn publish(self, document: &Document<'_>, collections: &mut UICollectionRows) {
        for (name, text) in self.text {
            let _ = document.set_binding(UIBindingId::from_name(name), UIValue::Text(text));
        }
        for (name, flag) in self.flags {
            let _ = document.set_binding(UIBindingId::from_name(name), UIValue::Boolean(flag));
        }
        for (name, number) in self.numbers {
            let _ = document.set_binding(UIBindingId::from_name(name), UIValue::Number(number));
        }
        for (name, key) in self.keys {
            let _ = document.set_binding(
                UIBindingId::from_name(name),
                UIValue::CollectionKey(UICollectionKey::Text(key.to_owned())),
            );
        }
        for (name, rows) in self.collections {
            collections.publish(document, name, rows);
        }
    }
}
