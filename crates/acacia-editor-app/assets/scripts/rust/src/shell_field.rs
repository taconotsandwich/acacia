//! Shared inline editable text-field state machine and pending UI replacement
//! flushing used by editor panels and package shells.

use acacia_ui_api::{UIElementId, UIEventId, UIEventPhase};
use acacia_ui_controls::field::{FieldContext, FieldEdit, FieldEffect, FieldEvent};
use acacia_ui_script::{UIActionEvent, UIPresentationCommands};

/// Flushes queued field text replacements and deferred focus clearing onto UI
/// commands at publish time.
pub fn publish_pending_edits(
    commands: &mut UIPresentationCommands,
    replacements: &mut Vec<(UIElementId, String)>,
    clear_focus: &mut Option<u64>,
) {
    for (element, value) in replacements.drain(..) {
        commands.declare_access(element);
        commands.set_text(element, &value);
        commands.release_access(element);
    }
    if let Some(window) = clear_focus.take() {
        commands.clear_focus(window);
    }
}

#[derive(Clone)]
pub struct ShellFieldDraft<T> {
    pub source: UIElementId,
    pub target: T,
    pub value: String,
    pub bound: String,
    pub state: FieldEdit,
}

impl<T> ShellFieldDraft<T> {
    pub fn new(source: UIElementId, target: T, value: String, bound: String) -> Self {
        Self {
            source,
            target,
            value,
            bound,
            state: FieldEdit::default(),
        }
    }

    pub fn transition(&mut self, target: &str, focused: bool, event: FieldEvent) -> FieldEffect {
        self.state.transition(
            event,
            &FieldContext {
                text: &self.value,
                bound: &self.bound,
                target,
                focused,
                commit_on_blur: true,
                clear_on_accept: false,
                rejected: false,
            },
        )
    }
}

pub enum ShellFieldOutcome<T> {
    Handled,
    Commit(ShellFieldDraft<T>),
}

/// Holds an active field draft along with queued replacement text writes and
/// deferred focus-clear requests for a panel's inline fields.
#[derive(Clone)]
pub struct ShellFieldSession<T> {
    pub draft: Option<ShellFieldDraft<T>>,
    pub replacements: Vec<(UIElementId, String)>,
    pub clear_focus: Option<u64>,
}

impl<T> Default for ShellFieldSession<T> {
    fn default() -> Self {
        Self {
            draft: None,
            replacements: Vec::new(),
            clear_focus: None,
        }
    }
}

impl<T> ShellFieldSession<T> {
    pub fn cancel_with(&mut self, restored: impl FnOnce(&T) -> String) -> bool {
        let Some(draft) = self.draft.take() else {
            return false;
        };
        self.replacements.push((draft.source, restored(&draft.target)));
        true
    }

    pub fn cancel_to_bound(&mut self) -> bool {
        let Some(draft) = self.draft.take() else {
            return false;
        };
        self.replacements.push((draft.source, draft.bound));
        true
    }

    pub fn publish(&mut self, commands: &mut UIPresentationCommands) {
        publish_pending_edits(commands, &mut self.replacements, &mut self.clear_focus);
    }

    /// Maps `Submit End` / `Focus End` / `Submit Cancel` / `Mount End` events on
    /// the active draft element through `FieldEdit`.
    pub fn finish_event(
        &mut self,
        event: &UIActionEvent,
        target_stamp: impl FnOnce(&T) -> String,
    ) -> Option<ShellFieldOutcome<T>> {
        if !self.draft.as_ref().is_some_and(|draft| draft.source == event.source()) {
            return None;
        }
        let transition = match event.what() {
            (UIEventId::Submit, UIEventPhase::End) => FieldEvent::Accept,
            (UIEventId::Focus, UIEventPhase::End) => FieldEvent::Blur,
            (UIEventId::Submit, UIEventPhase::Cancel) => FieldEvent::Cancel,
            (UIEventId::Mount, UIEventPhase::End) => {
                self.draft = None;
                return Some(ShellFieldOutcome::Handled);
            }
            _ => return None,
        };
        let mut draft = self.draft.take().unwrap();
        let dirty = draft.state.dirty;
        let stamp = target_stamp(&draft.target);
        let effect = draft.transition(&stamp, transition != FieldEvent::Blur, transition);
        if let Some(value) = effect.replacement {
            self.replacements.push((draft.source, value));
        }
        if transition == FieldEvent::Cancel {
            self.clear_focus = Some(event.window());
        }
        if !effect.commit || !dirty {
            return Some(ShellFieldOutcome::Handled);
        }
        Some(ShellFieldOutcome::Commit(draft))
    }
}
