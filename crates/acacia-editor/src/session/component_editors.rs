//! `ComponentEditor<T>` hooks. An extension load declares which component
//! types have an editor, by descriptor key, and installs the hooks that run
//! them. The inspector runs `OnAdded` inside the attach undo step, `Validate`
//! before a field commit and `OnChanged` after an accepted one; every edit a
//! hook makes goes into the command it gates, so one undo takes it all back.

use std::collections::BTreeSet;

use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{ConsoleEntry, HeldScriptChange, HeldWorldCommand, MANAGED_SCRIPT_KEY_PREFIX};

type Hooks = Box<dyn ComponentEditorHooks + Send>;

/// The hook a component editor runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentEditorHook<'a> {
    /// The component was just attached (Unity's `Reset`).
    Added,
    /// A commit of `changed` is proposed; the hook may refuse it.
    Validate { changed: &'a str },
    /// A commit of `changed` was accepted.
    Changed { changed: &'a str },
}

impl ComponentEditorHook<'_> {
    fn name(self) -> &'static str {
        match self {
            Self::Added => "OnAdded",
            Self::Validate { .. } => "Validate",
            Self::Changed { .. } => "OnChanged",
        }
    }
}

/// What a hook sees of its component.
#[derive(Clone, Copy, Debug)]
pub struct ComponentEditorTarget<'a> {
    /// The component's descriptor key.
    pub component_type: &'a str,
    /// The component's serialized fields as the gated command leaves them:
    /// the descriptor defaults overlaid with the stored table.
    pub values: &'a acacia_binary::Table,
}

/// One field a hook sets: a field path (`speed`, `settings.range`,
/// `points[0]`) and the value in the inspector's text form.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentFieldEdit {
    pub path: String,
    pub value: String,
}

/// A refused commit. With `fixed`, the hook's edits repair the proposed
/// values and the commit goes ahead with them; without, it is dropped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentEditorRefusal {
    pub message: String,
    pub fixed: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ComponentEditorOutcome {
    pub edits: Vec<ComponentFieldEdit>,
    /// Set only by `Validate`.
    pub refusal: Option<ComponentEditorRefusal>,
}

/// Runs the hooks of the installed component editors.
pub trait ComponentEditorHooks: std::fmt::Debug {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, String>;
}

/// The installed component editors.
#[derive(Debug, Default)]
pub(super) struct ComponentEditorDomain {
    component_types: BTreeSet<String>,
    hooks: Option<Hooks>,
}

impl EditorSession {
    /// Install the component types that have a `ComponentEditor<T>`, by
    /// descriptor key, and the hooks that run them, replacing what an earlier
    /// extension load installed.
    pub fn replace_component_editors(
        &mut self,
        component_types: impl IntoIterator<Item = String>,
        hooks: Option<Hooks>,
    ) -> EditorCommandResult {
        let editors = self.extensions.component_editors_mut();
        editors.component_types = component_types.into_iter().collect();
        editors.hooks = hooks;
        EditorCommandResult::succeeded(
            "Component editors refreshed.",
            "extensions",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// The descriptor keys of the component types that have an editor.
    pub fn component_editors(&self) -> Vec<String> {
        self.extensions
            .component_editors()
            .component_types
            .iter()
            .cloned()
            .collect()
    }

    /// Run `commit` with its world command held back, so the editors of the
    /// scripts it touches run on it before it enters the history: `OnAdded`
    /// for each script it attaches, and for each script whose field
    /// `changed` it edits, `Validate` and then, unless that refused the
    /// commit, `OnChanged`. Their edits go into the same command.
    pub(super) fn commit_through_component_editors(
        &mut self,
        changed: Option<&str>,
        commit: impl FnOnce(&mut Self) -> EditorCommandResult,
    ) -> EditorCommandResult {
        let editors = self.extensions.component_editors();
        if editors.hooks.is_none() || editors.component_types.is_empty() {
            return commit(self);
        }
        self.workspace.state.hold_next_world_command();
        let result = commit(self);
        let Some(mut held) = self.workspace.state.take_held_world_command() else {
            return result;
        };
        if !result.is_success() {
            self.workspace.state.run_held_world_command(held);
            return result;
        }
        let Some(mut hooks) = self.extensions.component_editors_mut().hooks.take() else {
            self.workspace.state.run_held_world_command(held);
            return result;
        };
        let refusal = self.run_component_editors(hooks.as_mut(), &mut held, changed);
        self.extensions.component_editors_mut().hooks = Some(hooks);
        match refusal {
            Some(message) => EditorCommandResult::failed(
                message,
                "inspector",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
            ),
            None => {
                self.workspace.state.run_held_world_command(held);
                result
            }
        }
    }

    /// Run the hooks for every script `held` touches; the message of a
    /// refusal that drops the commit.
    fn run_component_editors(
        &mut self,
        hooks: &mut (dyn ComponentEditorHooks + Send),
        held: &mut HeldWorldCommand,
        changed: Option<&str>,
    ) -> Option<String> {
        for change in held.script_changes() {
            let component_type = format!("{MANAGED_SCRIPT_KEY_PREFIX}{}", change.script);
            if !self
                .extensions
                .component_editors()
                .component_types
                .contains(&component_type)
            {
                continue;
            }
            if change.added {
                self.run_component_hook(
                    hooks,
                    ComponentEditorHook::Added,
                    &component_type,
                    held,
                    &change,
                );
                continue;
            }
            let Some(changed) = changed else {
                continue;
            };
            let validate = ComponentEditorHook::Validate { changed };
            if let Some(refusal) =
                self.run_component_hook(hooks, validate, &component_type, held, &change)
            {
                self.push_console_entry(ConsoleEntry::warn(refusal.message.clone(), "inspector"));
                if !refusal.fixed {
                    return Some(refusal.message);
                }
            }
            let on_changed = ComponentEditorHook::Changed { changed };
            self.run_component_hook(hooks, on_changed, &component_type, held, &change);
        }
        None
    }

    /// Run one hook on the values `held` leaves the script with and apply its
    /// edits to `held`, unless it refuses the commit outright. A hook that
    /// fails, or edits that do not apply, are reported and leave `held` as
    /// it was.
    fn run_component_hook(
        &mut self,
        hooks: &mut (dyn ComponentEditorHooks + Send),
        hook: ComponentEditorHook<'_>,
        component_type: &str,
        held: &mut HeldWorldCommand,
        change: &HeldScriptChange,
    ) -> Option<ComponentEditorRefusal> {
        let state = &self.workspace.state;
        let values = state.held_script_values(held, &change.node_id, &change.script)?;
        let target = ComponentEditorTarget {
            component_type,
            values: &values,
        };
        let outcome = match hooks.run(hook, &target) {
            Ok(outcome) => outcome,
            Err(error) => {
                self.report_component_editor_error(&change.script, hook, &error);
                return None;
            }
        };
        if outcome
            .refusal
            .as_ref()
            .is_some_and(|refusal| !refusal.fixed)
        {
            return outcome.refusal;
        }
        let edits = outcome
            .edits
            .iter()
            .map(|edit| (edit.path.as_str(), edit.value.as_str()))
            .collect::<Vec<_>>();
        if !edits.is_empty() {
            if let Err(error) =
                self.workspace
                    .state
                    .edit_held_script(held, &change.node_id, &change.script, &edits)
            {
                self.report_component_editor_error(&change.script, hook, &error.to_string());
            }
        }
        outcome.refusal
    }

    fn report_component_editor_error(
        &mut self,
        script: &str,
        hook: ComponentEditorHook<'_>,
        error: &str,
    ) {
        self.push_console_entry(ConsoleEntry::error(
            format!(
                "The {script} component editor's {} failed: {error}",
                hook.name()
            ),
            "component editor",
        ));
    }
}
