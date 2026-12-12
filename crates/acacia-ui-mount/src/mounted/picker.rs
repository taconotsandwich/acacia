//! The nodes of the popup a color or date-like input picks its value in.
//!
//! The popup is one internal `popover="auto"` node under the document root,
//! made the first time an input opens it, and what it holds are `div`s that
//! name what they are in a `part` attribute. None of them is a node an
//! author wrote: selectors that count the root's children do not see the
//! popup, and only the user-agent picker sheet styles what is inside it.
//! These are the writes [`crate::systems::controls::picker`] builds and
//! updates it with.

use acacia_ui_core::dom::DomNode;
use acacia_ui_layout::DirtyFlags;

use super::MountedUiInstance;
use super::node::MountedNode;
use crate::popup::authored::POPOVER;

/// The attribute a picker node names what it is in.
pub(crate) const PART: &str = "part";

impl MountedUiInstance {
    /// Add one picker node: the popup itself under the document root when
    /// `parent` is `None`, otherwise a `div` holding `part` inside `parent`.
    pub(crate) fn push_picker_node(&mut self, parent: Option<u32>, part: &str) -> u32 {
        let node = self.dom.nodes.len() as u32;
        let mut dom_node = DomNode::new("div");
        dom_node.attributes.push((PART.to_owned(), part.to_owned()));
        let parent = match parent {
            Some(parent) => parent,
            None => {
                dom_node.attributes.push((POPOVER.to_owned(), "auto".to_owned()));
                self.root()
            }
        };
        self.dom.nodes.push(dom_node);
        super::live::set_parent(&mut self.dom.nodes, node, Some(parent));
        self.dom.nodes[parent as usize].children.push(node);
        let mut mounted = MountedNode::new();
        mounted.in_picker = true;
        self.nodes.push(mounted);
        self.live.push_live();
        self.reserve_slots(self.dom.nodes.len());
        if self.nodes[parent as usize].taffy_node.is_some() {
            self.queue_layout_subtree(parent);
        }
        node
    }

    /// Replace the declarations written on a picker node, which is where a
    /// thumb stands and what colour an area shows.
    pub(crate) fn set_picker_style(&mut self, node: u32, css: &str) {
        let declarations = acacia_ui_style::parse_inline_style(css);
        let entry = &mut self.nodes[node as usize];
        if entry.inline_style.as_deref() == Some(declarations.as_slice()) {
            return;
        }
        entry.inline_style = Some(declarations);
        self.mark_dirty_slot(node, DirtyFlags::STYLE_DIRTY);
    }

    /// Show `text` in a picker node.
    pub(crate) fn set_picker_text(&mut self, node: u32, text: &str) {
        if self.nodes[node as usize].text.as_deref() == Some(text) {
            return;
        }
        self.nodes[node as usize].text = Some(text.to_owned());
        self.inline_layout.invalidate_inputs(node);
        self.mark_dirty_slot(
            node,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        if self.nodes[node as usize].taffy_node.is_some()
            && !self.inline_layout.manages(node)
            && !self.inline_layout.contexts.contains_key(&node)
        {
            self.queue_layout_subtree(node);
            crate::systems::inline_layout::stage_context(self, node);
        }
    }

    /// Show or hide a picker node.
    pub(crate) fn set_picker_shown(&mut self, node: u32, shown: bool) {
        self.set_visible_slot(node, shown);
    }

    /// Restyle the popup and everything in it, which is what pointing it at
    /// another input costs: its box is that input's `::-acacia-picker`, and
    /// what it holds inherits from that box.
    pub(crate) fn restyle_picker(&mut self, host: u32) {
        let mut stack = vec![host];
        while let Some(node) = stack.pop() {
            self.mark_dirty_slot(node, DirtyFlags::STYLE_DIRTY);
            stack.extend_from_slice(&self.dom.nodes[node as usize].children);
        }
    }
}
