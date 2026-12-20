//! The keys the markup cannot name. The New Project dialog dismisses through
//! the managed `<dialog>` popup path; what is left is `/` to focus the project
//! filter, New Project on the platform's accelerator (Command on macOS and
//! Control elsewhere), Escape in the filter, which clears it, and the list keys
//! for when focus is on nothing: the arrows step the selection and Enter opens
//! it.
//!
//! Focus walks the project rows by itself, so the row focus lands on becomes
//! the selection, the way a list box selects what it focuses, and Enter on
//! that row opens it.

use std::path::Path;

use acacia_launcher::presentation::list::ProjectRow;
use acacia_ui_api::{
    UIActionId, UICommandId, UICommandResultValueData, UIDocumentInstanceId, UIElementId, presentation::UICollectionKey,
};
use acacia_ui_script::{UIEvent, UIPresentationCommands, UIPresentationSnapshot};
use acacia_window::{WindowKeyModifiers, WindowKeyPress};

use crate::commands;
use crate::state::{LauncherState, Tab};

#[derive(Clone, Default)]
pub(crate) struct Keys {
    /// The project row focus is on, when it is on one.
    row: Option<UIElementId>,
    /// The filter field, once the document has said which element it is.
    filter: Option<UIElementId>,
    /// The question that asks the document for the filter field.
    lookup: Option<UICommandId>,
    /// Whether `/` asked for the filter field and it has not had focus yet.
    find: bool,
}

impl Keys {
    /// Ask a newly mounted document for its filter field.
    pub(crate) fn mount(&mut self, commands: &mut UIPresentationCommands, document: UIDocumentInstanceId) {
        *self = Self {
            lookup: Some(commands.find_element(document, "project-filter")),
            ..Self::default()
        };
    }

    /// Take the filter field from the snapshot that answers for it.
    pub(crate) fn poll(&mut self, snapshot: &UIPresentationSnapshot) {
        if let Some(result) = self.lookup.and_then(|lookup| snapshot.result(lookup)) {
            if let Ok(UICommandResultValueData::Element(element)) = result.value.data() {
                self.filter = Some(element);
            }
            self.lookup = None;
        }
    }

    /// Follow one UI event: focus that lands on a project row selects it,
    /// and `/` asks for the filter field.
    pub(crate) fn follow(&mut self, state: &mut LauncherState, event: &UIEvent) {
        match event.event_type() {
            "focus" => {
                let key = match event.collection_key() {
                    Some(UICollectionKey::Text(key))
                        if state
                            .controller
                            .projects()
                            .iter()
                            .any(|project| project.path == Path::new(key)) =>
                    {
                        Some(key.as_str())
                    }
                    _ => None,
                };
                self.row = key.map(|key| {
                    if !selected(state, key) {
                        state.select(key);
                    }
                    event.target()
                });
            }
            "blur" if self.row == Some(event.target()) => {
                self.row = None;
            }
            _ => {
                if let Some(command) = event.as_command()
                    && command.command == UIActionId::from_name("--focus-filter")
                {
                    self.find = true;
                }
            }
        }
    }

    /// Answer this frame's presses, with focus on `focused`. The sheet owns
    /// the keys while it is open, and a control focus is on takes the arrows
    /// and Enter itself.
    pub(crate) fn press(
        &mut self,
        state: &mut LauncherState,
        presses: &[WindowKeyPress],
        focused: Option<UIElementId>,
    ) {
        let accelerator = WindowKeyModifiers {
            meta: cfg!(target_os = "macos"),
            control: !cfg!(target_os = "macos"),
            ..WindowKeyModifiers::default()
        };
        for press in presses {
            if state.controller.wizard().open {
                return;
            }
            let plain = press.modifiers == WindowKeyModifiers::default();
            let list = plain && state.tab == Tab::Projects;
            match press.control_path.strip_prefix("Keyboard/") {
                Some("Slash") if list && focused != self.filter => {
                    self.find = true;
                }
                Some("KeyN") if press.modifiers == accelerator => {
                    commands::run(state, "new-project", None);
                }
                Some(key @ ("ArrowUp" | "ArrowDown")) if list && focused.is_none() => {
                    step(state, key == "ArrowDown");
                }
                Some("Enter") if list && (focused.is_none() || focused == self.row) => {
                    commands::run(state, "open-editor", None);
                }
                Some("Escape") if plain && focused.is_some() && focused == self.filter => {
                    commands::run(state, "clear-filter", None);
                }
                Some("Delete") if list && (focused.is_none() || focused == self.row) => {
                    commands::run(state, "delete-project", None);
                }
                Some("Backspace")
                    if state.tab == Tab::Projects
                        && press.modifiers == accelerator
                        && (focused.is_none() || focused == self.row) =>
                {
                    commands::run(state, "delete-project", None);
                }
                _ => {}
            }
        }
    }

    /// Focus the filter field when `/` asked for it and the document has said
    /// which element it is.
    pub(crate) fn focus(&mut self, commands: &mut UIPresentationCommands) {
        if let Some(filter) = self.filter.filter(|_| self.find) {
            commands.focus(filter);
            self.find = false;
        }
    }

    /// Whether `focus` has something to send.
    pub(crate) fn focusing(&self) -> bool {
        self.find && self.filter.is_some()
    }
}

/// Whether the project at `key` is the selection.
fn selected(state: &LauncherState, key: &str) -> bool {
    state
        .controller
        .selection()
        .is_some_and(|project| project.path == Path::new(key))
}

/// Move the selection one project down the list, or up it, starting at the
/// first or the last project when none is selected and stopping at the ends.
fn step(state: &mut LauncherState, down: bool) {
    let projects: Vec<String> = state
        .controller
        .project_rows()
        .into_iter()
        .filter_map(|row| match row {
            ProjectRow::Project { project, .. } => Some(project.path.to_string_lossy().into()),
            ProjectRow::Header { .. } => None,
        })
        .collect();
    let at = projects.iter().position(|key| selected(state, key));
    let next = match (at, down) {
        (None, true) => Some(0),
        (None, false) => projects.len().checked_sub(1),
        (Some(at), true) => Some((at + 1).min(projects.len() - 1)),
        (Some(at), false) => Some(at.saturating_sub(1)),
    };
    if let Some(key) = next.and_then(|next| projects.get(next)) {
        state.select(key);
    }
}
