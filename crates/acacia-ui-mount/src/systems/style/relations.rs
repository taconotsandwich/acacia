use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_text::Direction;
use acacia_ui_api::UIStateId;
use acacia_ui_style::{Declaration, DomAccess, PseudoState};

use crate::mounted::MountedDom;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Children(u32),
    Parent(u32),
    Input(u32),
    Interaction(u32),
    Selection(u32),
    /// The text inside an element, as its automatic direction reads it.
    Text(u32),
}

#[derive(Default)]
pub struct RelationIndex {
    readers: HashMap<Read, HashSet<u32>>,
    inputs: HashMap<u32, Vec<Read>>,
    pub pending: BTreeSet<u32>,
}

impl RelationIndex {
    fn changed(&mut self, read: Read) {
        if let Some(readers) = self.readers.get(&read) {
            self.pending.extend(readers);
        }
    }

    pub(crate) fn children_changed(&mut self, node: u32) {
        self.changed(Read::Children(node));
    }

    pub(crate) fn parent_changed(&mut self, node: u32) {
        self.changed(Read::Parent(node));
    }

    pub(crate) fn changed_interaction(&mut self, node: u32) {
        self.changed(Read::Interaction(node));
    }

    pub fn input_changed(&mut self, node: u32) {
        self.changed(Read::Input(node));
    }

    pub(crate) fn selection_changed(&mut self, node: u32) {
        self.changed(Read::Selection(node));
    }

    pub(crate) fn text_changed(&mut self, node: u32) {
        self.changed(Read::Text(node));
    }

    pub fn replace(&mut self, reader: u32, reads: Vec<Read>) {
        if let Some(previous) = self.inputs.remove(&reader) {
            for read in previous {
                let readers = self.readers.get_mut(&read).unwrap();
                readers.remove(&reader);
                if readers.is_empty() {
                    self.readers.remove(&read);
                }
            }
        }
        for &read in &reads {
            self.readers.entry(read).or_default().insert(reader);
        }
        if !reads.is_empty() {
            self.inputs.insert(reader, reads);
        }
        self.pending.remove(&reader);
    }
}

pub(super) struct TrackedDom<'a> {
    view: MountedDom<'a>,
    reads: RefCell<Vec<Read>>,
}

impl<'a> TrackedDom<'a> {
    pub fn new(view: MountedDom<'a>) -> Self {
        Self {
            view,
            reads: RefCell::new(Vec::new()),
        }
    }

    fn note(&self, read: Read) {
        let mut reads = self.reads.borrow_mut();
        if !reads.contains(&read) {
            reads.push(read);
        }
    }

    pub fn finish(self) -> Vec<Read> {
        self.reads.into_inner()
    }
}

impl DomAccess for TrackedDom<'_> {
    fn tag(&self, idx: u32) -> &str {
        self.view.tag(idx)
    }
    fn id(&self, idx: u32) -> Option<&str> {
        self.view.id(idx)
    }
    fn classes(&self, idx: u32) -> &[String] {
        self.note(Read::Input(idx));
        DomAccess::classes(&self.view, idx)
    }
    fn pseudo_state(&self, idx: u32) -> PseudoState {
        self.note(Read::Interaction(idx));
        self.view.pseudo_state(idx)
    }
    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.note(Read::Parent(idx));
        self.view.parent_idx(idx)
    }
    fn child_count(&self, idx: u32) -> usize {
        self.note(Read::Children(idx));
        self.view.child_count(idx)
    }
    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        self.note(Read::Children(idx));
        self.view.child_at(idx, position)
    }
    fn has_content(&self, idx: u32) -> bool {
        self.note(Read::Children(idx));
        self.view.has_content(idx)
    }
    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.note(Read::Input(idx));
        self.view.attribute(idx, name)
    }
    fn authored_attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.view.authored_attribute(idx, name)
    }
    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        self.view.inline_declarations(idx)
    }
    fn is_checked(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        if self.view.tag(idx) == "option" {
            self.note(Read::Parent(idx));
            if let Some(parent) = self.view.parent_idx(idx) {
                self.note(Read::Parent(parent));
            }
            if let Some(select) = crate::systems::controls::select::option_owner(self.view, idx) {
                self.note(Read::Selection(select));
            }
        }
        DomAccess::is_checked(&self.view, idx)
    }
    fn is_disabled(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        acacia_ui_style::selector::is_control_disabled(
            self,
            idx,
            |dom, node| matches!(dom.attribute(node, "disabled"), Some(v) if v != "false"),
        )
    }
    fn is_enabled(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        acacia_ui_style::selector::is_control_enabled(self, idx)
    }
    fn is_read_write(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        self.note(Read::Children(idx));
        let has_slot =
            self.view.element_children(idx).next().is_none() && self.view.direct_text_nodes(idx).count() <= 1;
        acacia_ui_style::selector::is_control_read_write(self, idx, has_slot)
    }
    fn is_in_range(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_in_range(&self.view, idx)
    }
    fn is_out_of_range(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_out_of_range(&self.view, idx)
    }
    fn is_default(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_default(&self.view, idx)
    }
    fn is_open(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_open(&self.view, idx)
    }
    fn is_popover_open(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_popover_open(&self.view, idx)
    }
    fn is_modal(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_modal(&self.view, idx)
    }
    fn select_picker_owner(&self, idx: u32) -> Option<u32> {
        DomAccess::select_picker_owner(&self.view, idx)
    }
    fn has_custom_state(&self, idx: u32, state: UIStateId) -> bool {
        self.note(Read::Input(idx));
        self.view.has_custom_state(idx, state)
    }
    fn is_indeterminate(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_indeterminate(&self.view, idx)
    }
    fn is_placeholder_shown(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        self.view.is_placeholder_shown(idx)
    }
    fn computed_display(&self, idx: u32) -> Option<acacia_ui_style::Display> {
        self.view.computed_display(idx)
    }
    fn auto_directionality(&self, idx: u32) -> Option<Direction> {
        self.note(Read::Text(idx));
        self.view.auto_directionality(idx)
    }
}
