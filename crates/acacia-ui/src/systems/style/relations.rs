use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_ui_api::UiStateId;
use acacia_ui_style::{Declaration, DomAccess, PseudoState};

use crate::mounted::MountedDom;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Read {
    Children(u32),
    Parent(u32),
    Input(u32),
    Selection(u32),
}

#[derive(Default)]
pub(crate) struct RelationIndex {
    readers: HashMap<Read, HashSet<u32>>,
    inputs: HashMap<u32, Vec<Read>>,
    pub(super) pending: BTreeSet<u32>,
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

    pub(crate) fn input_changed(&mut self, node: u32) {
        self.changed(Read::Input(node));
    }

    pub(crate) fn selection_changed(&mut self, node: u32) {
        self.changed(Read::Selection(node));
    }

    pub(super) fn replace(&mut self, reader: u32, reads: Vec<Read>) {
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
    subject: u32,
    reads: RefCell<Vec<Read>>,
}

impl<'a> TrackedDom<'a> {
    pub(super) fn new(view: MountedDom<'a>, subject: u32) -> Self {
        Self {
            view,
            subject,
            reads: RefCell::new(Vec::new()),
        }
    }

    fn note(&self, read: Read) {
        // The subject's own input writes already schedule its cascade.
        if read == Read::Input(self.subject) {
            return;
        }
        let mut reads = self.reads.borrow_mut();
        if !reads.contains(&read) {
            reads.push(read);
        }
    }

    pub(super) fn finish(self) -> Vec<Read> {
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
        self.note(Read::Input(idx));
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
    fn presentation_declarations(&self, idx: u32) -> &[Declaration] {
        self.view.presentation_declarations(idx)
    }
    fn is_checked(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_checked(&self.view, idx)
    }
    fn is_disabled(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_disabled(&self.view, idx)
    }
    fn has_custom_state(&self, idx: u32, state: UiStateId) -> bool {
        self.note(Read::Input(idx));
        self.view.has_custom_state(idx, state)
    }
    fn is_indeterminate(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_indeterminate(&self.view, idx)
    }
    fn is_selected(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        let mut current = idx;
        while let Some(parent) = self.parent_idx(current) {
            self.note(Read::Selection(parent));
            current = parent;
        }
        if let Some(parent) = self.view.parent_idx(idx) {
            self.note(Read::Children(parent));
            if self.view.tag(parent) == "tabs" && self.view.tag(idx) != "tab" {
                for &child in self.view.children(parent) {
                    if self.view.tag(child) == "tab" {
                        self.note(Read::Input(child));
                    }
                }
            }
        }
        DomAccess::is_selected(&self.view, idx)
    }
    fn is_placeholder_shown(&self, idx: u32) -> bool {
        self.note(Read::Input(idx));
        self.view.is_placeholder_shown(idx)
    }
}
