use super::{MountedSelection, MountedUiInstance};
use acacia_ui_layout::DirtyFlags;

impl MountedUiInstance {
    /// What the element at `idx` has selected.
    pub fn selection_at(&self, idx: u32) -> &MountedSelection {
        self.view().selection(idx)
    }

    /// Replace what the element at `idx` has selected, reporting whether it
    /// changed.
    ///
    /// What is selected is what the element draws as selected and what a reader
    /// is told is selected, so a selection that changed repaints and says
    /// something else. A select's derived label changes its text layout too.
    pub fn set_selection_at(&mut self, idx: u32, selection: MountedSelection) -> bool {
        let select = crate::systems::controls::select::is_select(self.view(), idx);
        let Ok(selection) = self.normalized_selection(idx, selection) else {
            return false;
        };
        let Some(selection) =
            crate::systems::controls::panels::normalize(self.view(), idx, selection)
        else {
            return false;
        };
        if self.nodes[idx as usize].selection == selection {
            return false;
        }
        if self.keyed_view(idx).is_some() {
            if let Some(pending) = self
                .pending_selections
                .iter_mut()
                .find(|pending| pending.element == idx)
            {
                pending.selection = selection.clone();
            } else {
                self.pending_selections
                    .push(super::keyed::PendingSelection {
                        element: idx,
                        selection: selection.clone(),
                    });
            }
        }
        self.nodes[idx as usize].selection = selection;
        self.structural_readers.selection_changed(idx);
        crate::systems::controls::panels::selection_changed(self, idx);
        if select {
            self.mark_dirty(idx, DirtyFlags::LAYOUT_DIRTY);
            for option in crate::systems::controls::select::options(self.view(), idx) {
                self.mark_dirty(option, DirtyFlags::STYLE_DIRTY);
            }
        }
        self.mark_dirty(idx, DirtyFlags::PAINT_DIRTY);
        // `:selected` is a question a child answers about its parent, so a new
        // selection restyles the children and nothing else. The element that
        // selects is not one of them: what it has selected changed, not what it
        // is.
        let children: Vec<u32> = self.dom().element_children(idx).collect();
        for child in children {
            self.mark_dirty(child, DirtyFlags::STYLE_DIRTY);
        }
        true
    }
}
