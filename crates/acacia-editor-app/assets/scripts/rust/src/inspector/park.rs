//! What becomes of a field's unsaved edit once the user moves on. A press
//! anywhere but the field commits it first, as Slint's FlatField commits on
//! blur. Slint parks text focus whenever a refresh changes the inspector
//! target (`surface_sync.rs:19, 50, 86`): a focused field in any window
//! blurs, and its unsaved edit is dropped, never committed to the new target.

use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    state::EditorPanelSnapshot,
};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UiEventId, UiEventPhase};
use acacia_ui_controls::field::FieldEvent;
use acacia_ui_script::UiActionEvent;

use super::{Edit, Inspector, commit};

impl Inspector {
    /// Commits the unsaved edit before a press anywhere but its own field
    /// reaches what it pressed.
    ///
    /// A checkbox, a dropdown, an icon toggle or a hierarchy row takes no
    /// focus from the field, so no blur would commit it. The press commits it
    /// as that blur would, before the control it reached changes the value
    /// or the target the edit was typed against.
    pub fn commit_before_press(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        if event.what() != (UiEventId::Press, UiEventPhase::Start)
            || self.draft.as_ref().is_none_or(|(source, _)| *source == event.source())
        {
            return None;
        }
        self.finish(FieldEvent::Blur, session)
    }

    /// Ends the unsaved edit with `event`: commits it when the field state
    /// says so, and restores the field when it should show the bound value
    /// again or the commit was rejected.
    pub(super) fn finish(
        &mut self,
        event: FieldEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), crate::actions::ShellActionError>> {
        let (source, mut draft) = self.draft.take()?;
        let effect = draft.transition(event);
        if let Some(value) = effect.replacement {
            self.replacements.push((source, value));
        }
        if !effect.commit {
            return Some(Ok(()));
        }
        let bound = draft.bound.clone();
        let result = commit(session, draft);
        if result.is_err() {
            self.replacements.push((source, bound));
        }
        Some(result)
    }

    /// Blurs this window's focused text field once the inspector's target
    /// changes, and drops the field's unsaved edit.
    pub fn park(
        &mut self,
        snapshot: &EditorPanelSnapshot,
        window: Option<acacia_window::WindowId>,
        text_focused: bool,
    ) {
        let target = (
            snapshot.inspector_target_id.clone(),
            snapshot.inspector_target_type.clone(),
        );
        let changed = self.target.as_ref().is_some_and(|last| *last != target);
        self.target = Some(target);
        if changed {
            self.fields.scrub.clear();
        }
        let Some(window) = window.filter(|_| changed && text_focused) else {
            return;
        };
        self.clear_focus = Some(window.0);
        let Some((source, draft)) = self.draft.take() else {
            return;
        };
        // A field row belongs to its target and goes with it; the name and
        // label fields stay, so they show the new target's value again.
        if matches!(draft.edit, Edit::Name(_) | Edit::Labels(_)) {
            let structure = AssetStructurePanel::from_snapshot(snapshot);
            let panel = InspectorPanel::from_snapshot(snapshot, &structure);
            let value = match draft.edit {
                Edit::Name(_) => panel.target.name,
                _ => panel.target.asset_labels,
            };
            self.replacements.push((source, value));
        }
    }
}
