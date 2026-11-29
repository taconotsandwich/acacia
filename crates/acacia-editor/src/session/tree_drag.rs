use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::presentation::hierarchy::world_hierarchy_rows;
use crate::presentation::tree_drag::{TreeDrag, TreeDrop};
use crate::state::DropPosition;

impl EditorSession {
    pub fn edit_asset_structure(
        &mut self,
        asset: &str,
        action: crate::package::AssetStructureAction<'_>,
    ) -> EditorCommandResult {
        let panel = crate::presentation::asset_structure::AssetStructurePanel::from_snapshot(
            &self.snapshot(),
        );
        if panel.asset_id != asset || !panel.authorable {
            return stale_drag();
        }
        let Some(provider) = crate::package::asset_structure_editing(&panel) else {
            return stale_drag();
        };
        (provider.edit)(self, asset, action)
    }

    pub fn begin_hierarchy_drag(&mut self, source: &str) -> bool {
        self.cancel_hierarchy_drag();
        let snapshot = self.snapshot();
        if !snapshot.presentation.hierarchy.filter.is_empty() {
            return false;
        }
        self.presentation.hierarchy.drag = TreeDrag::capture(
            &snapshot.project_path,
            snapshot.world_document_path.as_deref().unwrap_or_default(),
            source,
            &world_hierarchy_rows(&snapshot),
        );
        self.presentation.hierarchy.drag.is_some()
    }

    pub fn cancel_hierarchy_drag(&mut self) {
        self.presentation.hierarchy.drag = None;
    }

    pub fn finish_hierarchy_drag(
        &mut self,
        index: i32,
        position: DropPosition,
    ) -> (EditorCommandResult, Option<TreeDrop>) {
        let Some(drag) = self.presentation.hierarchy.drag.take() else {
            return (stale_drag(), None);
        };
        let snapshot = self.snapshot();
        if !snapshot.presentation.hierarchy.filter.is_empty() {
            return (stale_drag(), None);
        }
        let Some(drop) = drag.resolve(
            &snapshot.project_path,
            snapshot.world_document_path.as_deref().unwrap_or_default(),
            &world_hierarchy_rows(&snapshot),
            index,
            position,
        ) else {
            return (stale_drag(), None);
        };
        let result = self.move_node(&drop.source_id, &drop.target_id, drop.position);
        (result, Some(drop))
    }

    pub fn begin_asset_structure_drag(&mut self, source: &str) -> bool {
        use crate::presentation::asset_structure::AssetStructurePanel;
        self.cancel_asset_structure_drag();
        let snapshot = self.snapshot();
        let panel = AssetStructurePanel::from_snapshot(&snapshot);
        if !snapshot.presentation.asset_structure.filter.is_empty()
            || crate::package::asset_structure_editing(&panel).is_none()
            || !panel.authorable
        {
            return false;
        }
        self.presentation.asset_structure.drag =
            TreeDrag::capture(&snapshot.project_path, &panel.asset_id, source, &panel.rows);
        self.presentation.asset_structure.drag.is_some()
    }

    pub fn cancel_asset_structure_drag(&mut self) {
        self.presentation.asset_structure.drag = None;
    }

    pub fn finish_asset_structure_drag(
        &mut self,
        index: i32,
        position: DropPosition,
    ) -> EditorCommandResult {
        use crate::presentation::asset_structure::AssetStructurePanel;
        let Some(drag) = self.presentation.asset_structure.drag.take() else {
            return stale_drag();
        };
        let snapshot = self.snapshot();
        let panel = AssetStructurePanel::from_snapshot(&snapshot);
        if !snapshot.presentation.asset_structure.filter.is_empty()
            || crate::package::asset_structure_editing(&panel).is_none()
            || !panel.authorable
        {
            return stale_drag();
        }
        let Some(drop) = drag.resolve(
            &snapshot.project_path,
            &panel.asset_id,
            &panel.rows,
            index,
            position,
        ) else {
            return stale_drag();
        };
        let Some(provider) = crate::package::asset_structure_editing(&panel) else {
            return stale_drag();
        };
        (provider.move_element)(
            self,
            &panel.asset_id,
            &drop.source_id,
            &drop.target_id,
            position,
        )
    }
}

fn stale_drag() -> EditorCommandResult {
    EditorCommandResult::failed(
        "The hierarchy changed; the drag was discarded.",
        "hierarchy",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::World, EditorRefreshHint::Inspector],
    )
}

#[cfg(test)]
#[path = "../tests/session/tree_drag.rs"]
mod tests;
