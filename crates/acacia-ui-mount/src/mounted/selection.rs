use super::{MountedSelection, MountedUIInstance};
use acacia_ui_layout::DirtyFlags;

impl MountedUIInstance {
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
    pub(super) fn set_selection_slot(&mut self, idx: u32, selection: MountedSelection) -> bool {
        let select = crate::systems::controls::select::is_select(self.view(), idx);
        let Ok(selection) = self.normalized_selection(idx, selection) else {
            return false;
        };
        let Some(selection) = crate::systems::controls::panels::normalize(self.view(), idx, selection) else {
            return false;
        };
        if self.nodes[idx as usize].selection == selection {
            return false;
        }
        if self.keyed_view(idx).is_some() {
            let id = self.identify(idx);
            if let Some(pending) = self
                .pending_selections
                .iter_mut()
                .find(|pending| pending.element == idx)
            {
                pending.id = id;
                pending.selection = selection.clone();
            } else {
                self.pending_selections.push(super::keyed::PendingSelection {
                    element: idx,
                    id,
                    selection: selection.clone(),
                });
            }
        }
        self.nodes[idx as usize].selection = selection;
        self.structural_readers.selection_changed(idx);
        crate::systems::controls::panels::selection_changed(self, idx);
        if select {
            self.mark_dirty_slot(idx, DirtyFlags::LAYOUT_DIRTY);
            // An option draws its checkmark from the selection, so it repaints
            // even when no rule restyles it.
            for option in crate::systems::controls::select::options(self.view(), idx) {
                self.mark_dirty_slot(option, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
            if let Some(content) = crate::systems::controls::select::selected_content(self.view(), idx) {
                let label = crate::systems::controls::select::selected_label(self.view(), idx);
                // A `selectedcontent` the author filled with elements has no
                // text to write and keeps what it holds.
                let _ = self.write_text_slot(content, &label);
            }
        } else {
            self.sync_selection_aria(idx);
        }
        self.mark_dirty_slot(idx, DirtyFlags::PAINT_DIRTY);
        let children: Vec<u32> = self.dom().element_children(idx).collect();
        for child in children {
            self.mark_dirty_slot(child, DirtyFlags::STYLE_DIRTY);
        }
        true
    }

    pub(crate) fn sync_selection_aria(&mut self, owner: u32) {
        if crate::systems::controls::select::is_select(self.view(), owner) {
            return;
        }
        let is_tabs = self.dom.nodes[owner as usize].tag == "acacia-tabs";
        let is_keyed_view = self.keyed_view(owner).is_some();
        let owner_tag = self.dom.nodes[owner as usize].tag.as_str();
        let is_table = owner_tag == "table";
        let children: Vec<u32> = self.dom.element_children(owner).collect();
        for child in children {
            let participates = if is_tabs {
                self.dom.nodes[child as usize].tag == "acacia-tab"
            } else if is_keyed_view {
                self.nodes[child as usize].item_key.is_some()
            } else {
                !is_table
            };
            if !participates {
                continue;
            }
            let selected = self.view().is_selected(child);
            self.sync_aria_selected_node(child, selected);
        }
    }

    fn sync_aria_selected_node(&mut self, child: u32, selected: bool) {
        if selected {
            self.set_value_slot(child, "aria-selected", "true");
        } else if self.view().value(child, "aria-selected").is_some_and(|v| v != "false") {
            if self.dom.nodes[child as usize].attribute("aria-selected").is_some() {
                self.set_value_slot(child, "aria-selected", "false");
            } else {
                self.clear_value_slot(child, "aria-selected");
            }
        }
    }
}
