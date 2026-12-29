//! `ComponentEditor<T>` hooks. An extension load declares which component
//! types have an editor, by descriptor key, and installs the hooks that run
//! them. The inspector runs `OnAdded` inside the attach undo step, `Validate`
//! before a field commit and `OnChanged` after an accepted one; every edit a
//! hook makes goes into the command it gates, so one undo takes it all back.

use std::collections::BTreeMap;

use acacia_core::Aabb3D;

use super::component_editor_guis::ComponentEditorGui;
use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{
    ConsoleEntry, DISABLED_COMPONENT_KEY, EditorState, EditorStateError, HeldComponentChange, HeldComponentTarget,
    HeldWorldCommand,
};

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
    /// Frame Selected asks for the bounds to frame the component's node by.
    FrameBounds,
}

impl ComponentEditorHook<'_> {
    fn name(self) -> &'static str {
        match self {
            Self::Added => "OnAdded",
            Self::Validate { .. } => "Validate",
            Self::Changed { .. } => "OnChanged",
            Self::FrameBounds => "GetFrameBounds",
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

/// A value a component editor hook writes: inspector text for scalars and
/// short vectors, or structured JSON for arrays and tables.
#[derive(Clone, Debug, PartialEq)]
pub enum ComponentFieldEditValue {
    Text(String),
    Json(serde_json::Value),
}

/// One field a hook sets: a field path (`speed`, `settings.range`,
/// `points[0]`) and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentFieldEdit {
    pub path: String,
    pub value: ComponentFieldEditValue,
}

/// A refused commit. With `fixed`, the hook's edits repair the proposed
/// values and the commit goes ahead with them; without, it is dropped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentEditorRefusal {
    pub message: String,
    pub fixed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComponentEditorOutcome {
    pub edits: Vec<ComponentFieldEdit>,
    /// Set only by `Validate`.
    pub refusal: Option<ComponentEditorRefusal>,
    /// Set only by `FrameBounds`, when the editor has frame bounds.
    pub frame_bounds: Option<Aabb3D>,
}

/// Failure running an installed component editor hook.
#[derive(Debug, thiserror::Error)]
pub enum ComponentEditorHookError {
    #[error("The component editor has no provider")]
    MissingProvider,
    #[error("The Rust component editor code is unavailable")]
    RustUnavailable,
    #[error("The component's values could not be encoded: {0}")]
    EncodeRequest(#[source] serde_json::Error),
    #[error("The component editor reply is invalid: {0}.")]
    ParseReplyJson(#[source] serde_json::Error),
    #[error("The component editor reply is invalid: {0}.")]
    InvalidReplyField(String),
    #[error("{0}")]
    ManagedInvoke(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("{0}")]
    RustInvoke(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Runs the hooks of the installed component editors.
pub trait ComponentEditorHooks: std::fmt::Debug {
    fn run(
        &mut self,
        hook: ComponentEditorHook<'_>,
        target: &ComponentEditorTarget<'_>,
    ) -> Result<ComponentEditorOutcome, ComponentEditorHookError>;
}

/// The installed component editors.
#[derive(Debug, Default)]
pub(super) struct ComponentEditorDomain {
    /// Component descriptor key to whether the editor opts in to multi-edit.
    component_types: BTreeMap<String, bool>,
    hooks: Option<Hooks>,
    /// Inspector attribute descriptor key to whether the drawer opts in to
    /// multi-edit.
    field_drawers: BTreeMap<String, bool>,
    guis: Vec<ComponentEditorGui>,
}

impl ComponentEditorDomain {
    pub(super) fn has_editor(&self, component_type: &str) -> bool {
        self.component_types.contains_key(component_type)
    }

    pub(super) fn editor_supports_multi_edit(&self, component_type: &str) -> bool {
        self.component_types.get(component_type).copied().unwrap_or(false)
    }

    pub(super) fn has_field_drawer(&self, attribute: &str) -> bool {
        self.field_drawers.contains_key(attribute)
    }

    pub(super) fn field_drawer_supports_multi_edit(&self, attribute: &str) -> bool {
        self.field_drawers.get(attribute).copied().unwrap_or(false)
    }

    pub(super) fn guis(&self) -> &[ComponentEditorGui] {
        &self.guis
    }

    pub(super) fn set_guis(&mut self, guis: Vec<ComponentEditorGui>) {
        self.guis = guis;
    }
}

impl EditorSession {
    /// Install the component types that have a `ComponentEditor<T>`, by
    /// descriptor key and multi-edit opt-in, and the hooks that run them,
    /// replacing what an earlier extension load installed. The GUIs the old
    /// editors built go with them, so the new ones build their own.
    pub fn replace_component_editors(
        &mut self,
        component_types: impl IntoIterator<Item = (String, bool)>,
        hooks: Option<Hooks>,
    ) -> EditorCommandResult {
        let editors = self.extensions.component_editors_mut();
        editors.component_types = component_types.into_iter().collect();
        editors.hooks = hooks;
        editors.guis.clear();
        EditorCommandResult::succeeded(
            "Component editors refreshed.",
            "extensions",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// Install the inspector attributes that have a `FieldDrawer`, by
    /// descriptor key and multi-edit opt-in, replacing what an earlier
    /// extension load installed. The GUIs the old drawers built go with them,
    /// so the new ones build their own.
    pub fn replace_field_drawers(
        &mut self,
        attributes: impl IntoIterator<Item = (String, bool)>,
    ) -> EditorCommandResult {
        let editors = self.extensions.component_editors_mut();
        editors.field_drawers = attributes.into_iter().collect();
        editors.guis.clear();
        EditorCommandResult::succeeded(
            "Field drawers refreshed.",
            "extensions",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// The descriptor keys of the inspector attributes that have a drawer.
    pub fn field_drawers(&self) -> Vec<String> {
        self.extensions
            .component_editors()
            .field_drawers
            .keys()
            .cloned()
            .collect()
    }

    /// The descriptor keys of the component types that have an editor.
    pub fn component_editors(&self) -> Vec<String> {
        self.extensions
            .component_editors()
            .component_types
            .keys()
            .cloned()
            .collect()
    }

    /// The bounds Frame Selected frames node `node_id` by, in its own space:
    /// those of the first of its components or scripts, in descriptor key
    /// order, whose editor has frame bounds. None when no editor has them; an
    /// editor that fails is reported and passed over.
    pub fn component_editor_frame_bounds(&mut self, node_id: &str) -> Option<Aabb3D> {
        let editors = self.extensions.component_editors();
        let node = self
            .workspace
            .state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == node_id)?;
        let mut targets = node
            .components
            .keys()
            .filter(|name| name.as_str() != DISABLED_COMPONENT_KEY)
            .filter_map(|name| {
                let descriptor = self.workspace.state.find_component_descriptor(name)?;
                let key = descriptor.key.as_str();
                editors
                    .has_editor(key)
                    .then(|| (key.to_owned(), HeldComponentTarget::Component(name.clone())))
            })
            .chain(node.scripts.keys().filter_map(|script| {
                let behavior = self.workspace.state.find_script_behavior(script)?;
                let key = behavior.descriptor.key.as_str();
                editors
                    .has_editor(key)
                    .then(|| (key.to_owned(), HeldComponentTarget::Script(script.clone())))
            }))
            .collect::<Vec<_>>();
        targets.sort();
        let mut hooks = self.extensions.component_editors_mut().hooks.take()?;
        let bounds = targets.iter().find_map(|(component_type, target_kind)| {
            let values = match target_kind {
                HeldComponentTarget::Component(name) => self.workspace.state.component_values(node_id, name)?,
                HeldComponentTarget::Script(script) => self.workspace.state.script_values(node_id, script)?,
            };
            let target = ComponentEditorTarget {
                component_type,
                values: &values,
            };
            match hooks.run(ComponentEditorHook::FrameBounds, &target) {
                Ok(outcome) => outcome.frame_bounds,
                Err(error) => {
                    self.report_component_editor_error(
                        target_kind.name(),
                        ComponentEditorHook::FrameBounds,
                        &error.to_string(),
                    );
                    None
                }
            }
        });
        self.extensions.component_editors_mut().hooks = Some(hooks);
        bounds
    }

    /// Run `commit` with its world command held back, so the editors of the
    /// components and scripts it touches run on it before it enters the
    /// history: `OnAdded` for each one it attaches, and for each one whose
    /// field `changed` it edits, `Validate` and then, unless that refused the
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
        let mut run = HookRun::new(hooks.as_mut(), &self.extensions.component_editors().component_types);
        let refusal = run.run(&mut self.workspace.state, &mut held, changed);
        let reports = run.reports;
        self.extensions.component_editors_mut().hooks = Some(hooks);
        for entry in reports {
            self.push_console_entry(entry);
        }
        match refusal {
            Some(message) => refused_by_component_editor(message),
            None => {
                self.workspace.state.run_held_world_command(held);
                result
            }
        }
    }

    /// Run `write` on `state`, a state apart from the session's that holds
    /// a node only the running game holds, through the editors of the
    /// components and scripts it touches as
    /// [`Self::commit_through_component_editors`] runs them on an authored
    /// commit. The message of a refusal that drops the edit, or what `write`
    /// failed with.
    pub(in crate::session) fn write_through_component_editors(
        &mut self,
        state: &mut EditorState,
        changed: Option<&str>,
        write: impl FnOnce(&mut EditorState) -> Result<(), EditorStateError>,
    ) -> Result<Option<String>, EditorStateError> {
        if self.extensions.component_editors().component_types.is_empty() {
            return write(state).map(|()| None);
        }
        let Some(mut hooks) = self.extensions.component_editors_mut().hooks.take() else {
            return write(state).map(|()| None);
        };
        state.hold_next_world_command();
        let outcome = match (write(state), state.take_held_world_command()) {
            (Ok(()), Some(mut held)) => {
                let mut run = HookRun::new(hooks.as_mut(), &self.extensions.component_editors().component_types);
                let refusal = run.run(state, &mut held, changed);
                for entry in run.reports {
                    self.workspace.state.push_console_entry(entry);
                }
                if refusal.is_none() {
                    state.run_held_world_command(held);
                }
                Ok(refusal)
            }
            (written, _) => written.map(|()| None),
        };
        self.extensions.component_editors_mut().hooks = Some(hooks);
        outcome
    }

    fn report_component_editor_error(&mut self, script: &str, hook: ComponentEditorHook<'_>, error: &str) {
        self.push_console_entry(component_editor_failed(script, hook, error));
    }
}

/// The installed hooks, out of the session while they run on one held
/// command, and what they report on the Console.
struct HookRun<'a> {
    hooks: &'a mut (dyn ComponentEditorHooks + Send),
    component_types: &'a BTreeMap<String, bool>,
    reports: Vec<ConsoleEntry>,
}

impl<'a> HookRun<'a> {
    fn new(hooks: &'a mut (dyn ComponentEditorHooks + Send), component_types: &'a BTreeMap<String, bool>) -> Self {
        Self {
            hooks,
            component_types,
            reports: Vec::new(),
        }
    }

    /// Run the hooks for every component and script `held` touches on `state`;
    /// the message of a refusal that drops the commit.
    fn run(&mut self, state: &mut EditorState, held: &mut HeldWorldCommand, changed: Option<&str>) -> Option<String> {
        for change in held.component_changes() {
            let component_type = match &change.target {
                HeldComponentTarget::Component(name) => state
                    .find_component_descriptor(name)
                    .map(|descriptor| descriptor.key.as_str().to_owned()),
                HeldComponentTarget::Script(script) => state
                    .find_script_behavior(script)
                    .map(|behavior| behavior.descriptor.key.as_str().to_owned()),
            };
            let Some(component_type) = component_type else {
                continue;
            };
            if !self.component_types.contains_key(&component_type) {
                continue;
            }
            if change.added {
                self.run_hook(state, ComponentEditorHook::Added, &component_type, held, &change);
                continue;
            }
            let Some(changed) = changed else {
                continue;
            };
            let validate = ComponentEditorHook::Validate { changed };
            if let Some(refusal) = self.run_hook(state, validate, &component_type, held, &change) {
                self.reports
                    .push(ConsoleEntry::warn(refusal.message.clone(), "inspector"));
                if !refusal.fixed {
                    return Some(refusal.message);
                }
            }
            let on_changed = ComponentEditorHook::Changed { changed };
            self.run_hook(state, on_changed, &component_type, held, &change);
        }
        None
    }

    /// Run one hook on the values `held` leaves the component or script with
    /// and apply its edits to `held`, unless it refuses the commit outright. A
    /// hook that fails, or edits that do not apply, are reported and leave
    /// `held` as it was.
    fn run_hook(
        &mut self,
        state: &mut EditorState,
        hook: ComponentEditorHook<'_>,
        component_type: &str,
        held: &mut HeldWorldCommand,
        change: &HeldComponentChange,
    ) -> Option<ComponentEditorRefusal> {
        let values = match &change.target {
            HeldComponentTarget::Component(name) => state.held_component_values(held, &change.node_id, name)?,
            HeldComponentTarget::Script(script) => state.held_script_values(held, &change.node_id, script)?,
        };
        let target = ComponentEditorTarget {
            component_type,
            values: &values,
        };
        let outcome = match self.hooks.run(hook, &target) {
            Ok(outcome) => outcome,
            Err(error) => {
                self.reports
                    .push(component_editor_failed(change.target.name(), hook, &error.to_string()));
                return None;
            }
        };
        if outcome.refusal.as_ref().is_some_and(|refusal| !refusal.fixed) {
            return outcome.refusal;
        }
        if !outcome.edits.is_empty() {
            let applied = match &change.target {
                HeldComponentTarget::Component(name) => {
                    state.edit_held_component(held, &change.node_id, name, &outcome.edits)
                }
                HeldComponentTarget::Script(script) => {
                    state.edit_held_script(held, &change.node_id, script, &outcome.edits)
                }
            };
            if let Err(error) = applied {
                self.reports
                    .push(component_editor_failed(change.target.name(), hook, &error.to_string()));
            }
        }
        outcome.refusal
    }
}

fn component_editor_failed(script: &str, hook: ComponentEditorHook<'_>, error: &str) -> ConsoleEntry {
    ConsoleEntry::error(
        format!("The {script} component editor's {} failed: {error}", hook.name()),
        "component editor",
    )
}

/// The result of a commit a component editor's `Validate` refused.
pub(in crate::session) fn refused_by_component_editor(message: String) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "inspector",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector],
    )
}
