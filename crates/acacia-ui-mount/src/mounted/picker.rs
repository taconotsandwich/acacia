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

use super::node::MountedNode;
use super::{MountedDom, MountedUIInstance};
use crate::popup::authored::POPOVER;
use crate::systems::controls::date_field::DateField;
use crate::systems::controls::file::FileSelection;

/// The attribute a picker node names what it is in.
pub(crate) const PART: &str = "part";

impl MountedUIInstance {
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

    /// Set or take away an attribute of a picker node, which is how a cell
    /// says it is selected, disabled or where the keyboard is. Only the
    /// user-agent picker sheet reads these, so the node restyles itself.
    pub(crate) fn set_picker_attribute(&mut self, node: u32, name: &str, value: Option<&str>) {
        let changed = match value {
            Some(value) => self.set_value_slot(node, name, value),
            None => self.clear_value_slot(node, name),
        };
        if changed {
            self.mark_dirty_slot(node, DirtyFlags::STYLE_DIRTY);
        }
    }

    /// The segments date-like input `input` shows.
    pub(crate) fn date_field(&self, input: u32) -> Option<&DateField> {
        self.nodes[input as usize].date_field.as_deref()
    }

    /// Hold `field` as the segments `input` shows.
    pub(crate) fn set_date_field(&mut self, input: u32, field: Option<DateField>) {
        self.nodes[input as usize].date_field = field.map(Box::new);
    }

    /// The files the file input `input` holds.
    pub(crate) fn file_selection(&self, input: u32) -> Option<&FileSelection> {
        self.nodes[input as usize].file_selection.as_deref()
    }

    /// Hold `selection` as the files of `input`, or let them go.
    pub(crate) fn set_file_selection(&mut self, input: u32, selection: Option<FileSelection>) {
        self.nodes[input as usize].file_selection = selection.map(Box::new);
    }

    /// Show or hide a picker node.
    pub(crate) fn set_picker_shown(&mut self, node: u32, shown: bool) {
        self.set_hidden_slot(node, !shown);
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

impl<'a> MountedDom<'a> {
    /// The segments date-like input `input` shows, once it shows any.
    pub fn date_field(self, input: u32) -> Option<&'a DateField> {
        self.nodes[input as usize].date_field.as_deref()
    }

    /// The files the file input `input` holds.
    pub fn file_selection(self, input: u32) -> Option<&'a FileSelection> {
        self.nodes[input as usize].file_selection.as_deref()
    }
}
