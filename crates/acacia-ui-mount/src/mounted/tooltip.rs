//! The hint popover an element's `title` attribute shows.
//!
//! An element with a non-empty `title` owns one internal `popover="hint"`
//! node. It hangs under the document root, so it is laid out, drawn and
//! placed like any other popup, and it is opened by resting the pointer on
//! its owner, the way `interestfor` opens an authored hint. It is styled as
//! the owner's `::-acacia-tooltip`: it inherits from the owner rather than
//! from the root, and no selector sees it among the root's children.

use acacia_ui_core::dom::DomNode;
use acacia_ui_layout::DirtyFlags;

use super::MountedUIInstance;
use super::node::MountedNode;
use crate::popup::authored::{POPOVER, TITLE};

impl MountedUIInstance {
    /// The internal hint popover shown for `owner`'s `title`, if it has one.
    pub fn tooltip_node(&self, owner: u32) -> Option<u32> {
        self.nodes.get(owner as usize).and_then(|node| node.tooltip_node)
    }

    /// The element whose `title` `node` shows, when `node` is an internal hint
    /// popover.
    pub(crate) fn tooltip_owner(&self, node: u32) -> Option<u32> {
        self.nodes.get(node as usize).and_then(|node| node.tooltip_owner)
    }

    /// Bring `owner`'s internal hint popover in line with its `title`: create
    /// it for the first non-empty title, rewrite its text when the title
    /// changes, and close and hide it when the title goes away or is blank.
    pub(crate) fn sync_tooltip_node(&mut self, owner: u32) {
        if owner as usize >= self.nodes.len()
            || !self.dom.nodes[owner as usize].is_element()
            || self.nodes[owner as usize].tooltip_owner.is_some()
        {
            return;
        }
        let text = self
            .view()
            .value(owner, TITLE)
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned);
        match (text, self.nodes[owner as usize].tooltip_node) {
            (Some(text), Some(hint)) => self.write_tooltip_text(hint, Some(text)),
            (Some(text), None) => self.create_tooltip_node(owner, text),
            (None, Some(hint)) => {
                self.close_popup(hint);
                if self.tooltip_hover.is_some_and(|hover| hover.tooltip == hint) {
                    self.tooltip_hover = None;
                }
                self.write_tooltip_text(hint, None);
            }
            (None, None) => {}
        }
    }

    fn create_tooltip_node(&mut self, owner: u32, text: String) {
        let root = self.root();
        let hint = self.dom.nodes.len() as u32;
        assert!(
            owner < hint,
            "UI tooltip owner slot {owner} must precede hint slot {hint} (root: {root}, node count: {})",
            self.dom.nodes.len(),
        );
        let mut dom_node = DomNode::new("div");
        dom_node.attributes.push((POPOVER.to_owned(), "hint".to_owned()));
        self.dom.nodes.push(dom_node);
        super::live::set_parent(&mut self.dom.nodes, hint, Some(root));
        self.dom.nodes[root as usize].children.push(hint);
        let mut mounted = MountedNode::new();
        mounted.text = Some(text);
        mounted.tooltip_owner = Some(owner);
        self.nodes.push(mounted);
        self.live.push_live();
        self.nodes[owner as usize].tooltip_node = Some(hint);
        self.reserve_slots(self.dom.nodes.len());
        if self.nodes[root as usize].taffy_node.is_some() {
            self.queue_layout_subtree(root);
        }
    }

    /// Show `text` in `hint`, or hide it when there is none.
    fn write_tooltip_text(&mut self, hint: u32, text: Option<String>) {
        let hidden = text.is_none();
        if self.nodes[hint as usize].text == text && self.is_hidden_at(hint) == hidden {
            return;
        }
        self.nodes[hint as usize].text = text;
        self.set_hidden_slot(hint, hidden);
        self.inline_layout.invalidate_inputs(hint);
        self.mark_dirty_slot(
            hint,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        if self.nodes[hint as usize].taffy_node.is_some()
            && !self.inline_layout.manages(hint)
            && !self.inline_layout.contexts.contains_key(&hint)
        {
            self.queue_layout_subtree(hint);
            crate::systems::inline_layout::stage_context(self, hint);
        }
    }
}
