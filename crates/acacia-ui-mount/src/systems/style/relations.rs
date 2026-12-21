use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_core::Entity;
use acacia_text::Direction;
use acacia_ui_api::UIStateId;
use acacia_ui_style::{Declaration, DomAccess, PseudoState};

use crate::ecs_dom::UITreeView;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Children(Entity),
    Parent(Entity),
    Input(Entity),
    Interaction(Entity),
    Selection(Entity),
    /// The text inside an element, as its automatic direction reads it.
    Text(Entity),
}

#[derive(Default)]
pub struct RelationIndex {
    readers: HashMap<Read, HashSet<Entity>>,
    inputs: HashMap<Entity, Vec<Read>>,
    pub pending: BTreeSet<Entity>,
}

impl RelationIndex {
    fn changed(&mut self, read: Read) {
        if let Some(readers) = self.readers.get(&read) {
            self.pending.extend(readers);
        }
    }

    pub(crate) fn children_changed(&mut self, node: Entity) {
        self.changed(Read::Children(node));
    }

    pub(crate) fn parent_changed(&mut self, node: Entity) {
        self.changed(Read::Parent(node));
    }

    pub(crate) fn changed_interaction(&mut self, node: Entity) {
        self.changed(Read::Interaction(node));
    }

    pub fn input_changed(&mut self, node: Entity) {
        self.changed(Read::Input(node));
    }

    pub(crate) fn selection_changed(&mut self, node: Entity) {
        self.changed(Read::Selection(node));
    }

    pub(crate) fn text_changed(&mut self, node: Entity) {
        self.changed(Read::Text(node));
    }

    pub fn replace(&mut self, reader: Entity, reads: Vec<Read>) {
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

pub(super) struct TrackedDom<'a, 'w> {
    view: UITreeView<'a, 'w>,
    reads: RefCell<Vec<Read>>,
}

impl<'a, 'w> TrackedDom<'a, 'w> {
    pub fn new(view: UITreeView<'a, 'w>) -> Self {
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

impl DomAccess for TrackedDom<'_, '_> {
    fn tag(&self, idx: Entity) -> &str {
        self.view.tag(idx)
    }
    fn id(&self, idx: Entity) -> Option<&str> {
        self.view.id(idx)
    }
    fn classes(&self, idx: Entity) -> &[String] {
        self.note(Read::Input(idx));
        DomAccess::classes(&self.view, idx)
    }
    fn pseudo_state(&self, idx: Entity) -> PseudoState {
        self.note(Read::Interaction(idx));
        self.view.pseudo_state(idx)
    }
    fn parent_idx(&self, idx: Entity) -> Option<Entity> {
        self.note(Read::Parent(idx));
        self.view.parent_idx(idx)
    }
    fn child_count(&self, idx: Entity) -> usize {
        self.note(Read::Children(idx));
        self.view.child_count(idx)
    }
    fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
        self.note(Read::Children(idx));
        self.view.child_at(idx, position)
    }
    fn prev_element_sibling(&self, idx: Entity) -> Option<Entity> {
        let parent = self.parent_idx(idx)?;
        self.note(Read::Children(parent));
        self.view.prev_element_sibling(idx)
    }
    fn next_element_sibling(&self, idx: Entity) -> Option<Entity> {
        let parent = self.parent_idx(idx)?;
        self.note(Read::Children(parent));
        self.view.next_element_sibling(idx)
    }
    fn first_element_child(&self, idx: Entity) -> Option<Entity> {
        self.note(Read::Children(idx));
        self.view.first_element_child(idx)
    }
    fn last_element_child(&self, idx: Entity) -> Option<Entity> {
        self.note(Read::Children(idx));
        self.view.last_element_child(idx)
    }
    fn has_content(&self, idx: Entity) -> bool {
        self.note(Read::Children(idx));
        self.view.has_content(idx)
    }
    fn attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.note(Read::Input(idx));
        self.view.attribute(idx, name)
    }
    fn authored_attribute(&self, idx: Entity, name: &str) -> Option<&str> {
        self.view.authored_attribute(idx, name)
    }
    fn inline_declarations(&self, idx: Entity) -> &[Declaration] {
        self.view.inline_declarations(idx)
    }
    fn is_checked(&self, idx: Entity) -> bool {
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
    fn is_disabled(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        acacia_ui_style::selector::is_control_disabled(
            self,
            idx,
            |dom, node| matches!(dom.attribute(node, "disabled"), Some(v) if v != "false"),
        )
    }
    fn is_enabled(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        acacia_ui_style::selector::is_control_enabled(self, idx)
    }
    fn is_read_write(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        self.note(Read::Children(idx));
        let has_slot =
            self.view.element_children(idx).next().is_none() && self.view.direct_text_nodes(idx).count() <= 1;
        acacia_ui_style::selector::is_control_read_write(self, idx, has_slot)
    }
    fn is_in_range(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_in_range(&self.view, idx)
    }
    fn is_out_of_range(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_out_of_range(&self.view, idx)
    }
    fn is_default(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_default(&self.view, idx)
    }
    fn is_open(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_open(&self.view, idx)
    }
    fn is_popover_open(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_popover_open(&self.view, idx)
    }
    fn is_modal(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_modal(&self.view, idx)
    }
    fn select_picker_owner(&self, idx: Entity) -> Option<Entity> {
        DomAccess::select_picker_owner(&self.view, idx)
    }
    fn has_custom_state(&self, idx: Entity, state: UIStateId) -> bool {
        self.note(Read::Input(idx));
        self.view.has_custom_state(idx, state)
    }
    fn is_indeterminate(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        DomAccess::is_indeterminate(&self.view, idx)
    }
    fn is_placeholder_shown(&self, idx: Entity) -> bool {
        self.note(Read::Input(idx));
        self.view.is_placeholder_shown(idx)
    }
    fn computed_display(&self, idx: Entity) -> Option<acacia_ui_style::Display> {
        self.view.computed_display(idx)
    }
    fn auto_directionality(&self, idx: Entity) -> Option<Direction> {
        self.note(Read::Text(idx));
        self.view.auto_directionality(idx)
    }
}
