use super::MountedUiInstance;
use acacia_ui_layout::DirtyFlags;

impl MountedUiInstance {
    /// Mark what one change costs, and what it costs the nodes around it.
    ///
    /// A layout change resizes every ancestor's content, and a style change
    /// reaches every descendant through inheritance, so both fan out from the
    /// node that changed. The document is read for topology only; the flags are
    /// this instance's.
    pub(super) fn mark_dirty_slot(&mut self, index: u32, flags: DirtyFlags) {
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            self.inline_layout.invalidate_inputs(index);
            self.placements.invalidate(index);
        }
        let (dom, nodes) = (&self.dom, &mut self.nodes);
        nodes[index as usize].mark(flags);
        if flags.intersects(DirtyFlags::LAYOUT_DIRTY) {
            let mut current = dom.nodes[index as usize].parent;
            while let Some(parent_idx) = current {
                if nodes[parent_idx as usize].dirty.contains(DirtyFlags::LAYOUT_DIRTY) {
                    break;
                }
                nodes[parent_idx as usize].mark(DirtyFlags::LAYOUT_DIRTY);
                current = dom.nodes[parent_idx as usize].parent;
            }
        }
        if flags.intersects(DirtyFlags::STYLE_DIRTY) {
            if let Some(hint) = nodes[index as usize].tooltip_node
                && self.live.is_live(hint)
            {
                nodes[hint as usize].mark(DirtyFlags::STYLE_DIRTY);
            }
            let stack = &mut self.style_dirty_stack;
            stack.clear();
            stack.extend_from_slice(&dom.nodes[index as usize].children);
            while let Some(child_idx) = stack.pop() {
                stack.extend_from_slice(&dom.nodes[child_idx as usize].children);
                nodes[child_idx as usize].mark(DirtyFlags::STYLE_DIRTY);
                if let Some(hint) = nodes[child_idx as usize].tooltip_node
                    && self.live.is_live(hint)
                {
                    nodes[hint as usize].mark(DirtyFlags::STYLE_DIRTY);
                }
            }
        }
    }

    /// Mark every live node, for a viewport, stylesheet or font database change.
    pub fn mark_all_dirty(&mut self, flags: DirtyFlags) {
        let mut cursor = 0u32;
        while let Some(idx) = self.live.next_live_index(cursor) {
            self.nodes[idx as usize].mark(flags);
            cursor = idx + 1;
        }
    }

    /// Whether any live node is waiting for `flags`.
    pub fn any_dirty(&self, flags: DirtyFlags) -> bool {
        let mut cursor = 0u32;
        while let Some(idx) = self.live.next_live_index(cursor) {
            if self.nodes[idx as usize].dirty.intersects(flags) {
                return true;
            }
            cursor = idx + 1;
        }
        false
    }
}
