//! What the selector engine and the cascade see of a mounted document.
//!
//! Matching runs against the instance, not against the authored tree: a class
//! toggled at runtime, a control that was checked, a value that was typed, a
//! custom state a surface set and the pseudo state the input pass recomputed
//! all decide which rules apply.
//! Structure and authored identity come from the shared document underneath.

use acacia_ui_api::UiStateId;
use acacia_ui_style::{Declaration, DomAccess, PseudoState};

use super::{MountedDom, MountedUiInstance};

impl MountedUiInstance {
    pub(crate) fn find_local_selector(&self, origin: u32, source: &str) -> Option<u32> {
        let selectors = acacia_ui_style::parse_selector_list(source).ok()?;
        let (scope, range) = if let Some((view, item)) = self.projected_item(origin) {
            let item = &self.collections.projection(view)?.items[item];
            (item.root, item.root..item.root + item.length)
        } else {
            (self.dom.root, 0..self.document.dom.nodes.len() as u32)
        };
        let view = self.view();
        range.into_iter().find(|&node| {
            self.dom.nodes[node as usize].is_element()
                && selectors
                    .iter()
                    .any(|selector| selector.matches_in(&view, node, scope))
        })
    }
}

impl DomAccess for MountedDom<'_> {
    fn tag(&self, idx: u32) -> &str {
        &self.dom.nodes[idx as usize].tag
    }

    fn id(&self, idx: u32) -> Option<&str> {
        self.dom.nodes[idx as usize].id.as_deref()
    }

    fn classes(&self, idx: u32) -> &[String] {
        MountedDom::classes(*self, idx)
    }

    fn pseudo_state(&self, idx: u32) -> PseudoState {
        self.nodes[idx as usize].pseudo_state
    }

    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.dom.nodes[idx as usize].parent
    }

    fn child_count(&self, idx: u32) -> usize {
        self.dom.element_children(idx).count()
    }

    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        self.dom.element_children(idx).nth(position)
    }

    fn has_content(&self, idx: u32) -> bool {
        self.dom.nodes[idx as usize].children.iter().any(|child| {
            self.dom.nodes[*child as usize].is_element()
                || MountedDom::text(*self, *child).is_some_and(|text| !text.is_empty())
        })
    }

    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        MountedDom::value(*self, idx, name)
    }

    fn authored_attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.dom.nodes[idx as usize].attribute(name)
    }

    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        &self.dom.nodes[idx as usize].inline_style
    }

    fn presentation_declarations(&self, idx: u32) -> &[Declaration] {
        &self.nodes[idx as usize].presentation
    }

    fn is_checked(&self, idx: u32) -> bool {
        MountedDom::is_checked(*self, idx)
    }

    fn is_disabled(&self, idx: u32) -> bool {
        MountedDom::is_disabled(*self, idx)
    }

    fn has_custom_state(&self, idx: u32, state: UiStateId) -> bool {
        MountedDom::has_custom_state(*self, idx, state)
    }

    fn is_indeterminate(&self, idx: u32) -> bool {
        MountedDom::is_indeterminate(*self, idx)
    }

    fn is_selected(&self, idx: u32) -> bool {
        MountedDom::is_selected(*self, idx)
    }

    fn is_placeholder_shown(&self, idx: u32) -> bool {
        // The hint is derived per frame from the field's own state, so it is
        // asked for here rather than stored: what it is derived from -- the
        // committed text and the preedit -- is what the view already carries.
        crate::systems::controls::placeholder_display_text(*self, idx).is_some()
    }
}
