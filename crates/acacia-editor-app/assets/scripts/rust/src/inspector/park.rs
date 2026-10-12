//! Slint parks text focus whenever a refresh changes the inspector target
//! (`surface_sync.rs:19, 50, 86`): a focused field in any window blurs, and
//! its unsaved edit is dropped, never committed to the new target.

use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    state::EditorPanelSnapshot,
};

use super::{Edit, Inspector};

impl Inspector {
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
