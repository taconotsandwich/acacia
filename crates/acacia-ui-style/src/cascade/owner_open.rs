use acacia_text::Direction;
use acacia_ui_api::UIStateId;

use crate::property::Display;
use crate::pseudo::PseudoState;
use crate::selector::DomAccess;
use crate::specified::Declaration;

/// A tree that answers `:open` for one element from a given state and every
/// other question as the tree under it does.
///
/// A box the runtime styles as an owner's pseudo-element is up or down on its
/// own, which the owner's markup does not say, so the state is handed in and
/// a `:not(:open)::-acacia-tooltip` rule reads it the way
/// `select:open::picker(select)` reads a select.
pub(super) struct OwnerOpen<'a> {
    pub(super) dom: &'a dyn DomAccess,
    pub(super) owner: u32,
    pub(super) open: bool,
}

impl DomAccess for OwnerOpen<'_> {
    fn tag(&self, idx: u32) -> &str {
        self.dom.tag(idx)
    }

    fn id(&self, idx: u32) -> Option<&str> {
        self.dom.id(idx)
    }

    fn classes(&self, idx: u32) -> &[String] {
        self.dom.classes(idx)
    }

    fn pseudo_state(&self, idx: u32) -> PseudoState {
        self.dom.pseudo_state(idx)
    }

    fn parent_idx(&self, idx: u32) -> Option<u32> {
        self.dom.parent_idx(idx)
    }

    fn child_count(&self, idx: u32) -> usize {
        self.dom.child_count(idx)
    }

    fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
        self.dom.child_at(idx, position)
    }

    fn has_content(&self, idx: u32) -> bool {
        self.dom.has_content(idx)
    }

    fn attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.dom.attribute(idx, name)
    }

    fn authored_attribute(&self, idx: u32, name: &str) -> Option<&str> {
        self.dom.authored_attribute(idx, name)
    }

    fn inline_declarations(&self, idx: u32) -> &[Declaration] {
        self.dom.inline_declarations(idx)
    }

    fn is_checked(&self, idx: u32) -> bool {
        self.dom.is_checked(idx)
    }

    fn is_disabled(&self, idx: u32) -> bool {
        self.dom.is_disabled(idx)
    }

    fn is_enabled(&self, idx: u32) -> bool {
        self.dom.is_enabled(idx)
    }

    fn is_read_write(&self, idx: u32) -> bool {
        self.dom.is_read_write(idx)
    }

    fn is_read_only(&self, idx: u32) -> bool {
        self.dom.is_read_only(idx)
    }

    fn is_in_range(&self, idx: u32) -> bool {
        self.dom.is_in_range(idx)
    }

    fn is_out_of_range(&self, idx: u32) -> bool {
        self.dom.is_out_of_range(idx)
    }

    fn is_default(&self, idx: u32) -> bool {
        self.dom.is_default(idx)
    }

    fn is_open(&self, idx: u32) -> bool {
        if idx == self.owner {
            self.open
        } else {
            self.dom.is_open(idx)
        }
    }

    fn is_popover_open(&self, idx: u32) -> bool {
        self.dom.is_popover_open(idx)
    }

    fn is_modal(&self, idx: u32) -> bool {
        self.dom.is_modal(idx)
    }

    fn select_picker_owner(&self, idx: u32) -> Option<u32> {
        self.dom.select_picker_owner(idx)
    }

    fn has_custom_state(&self, idx: u32, state: UIStateId) -> bool {
        self.dom.has_custom_state(idx, state)
    }

    fn is_indeterminate(&self, idx: u32) -> bool {
        self.dom.is_indeterminate(idx)
    }

    fn is_placeholder_shown(&self, idx: u32) -> bool {
        self.dom.is_placeholder_shown(idx)
    }

    fn computed_display(&self, idx: u32) -> Option<Display> {
        self.dom.computed_display(idx)
    }

    fn auto_directionality(&self, idx: u32) -> Option<Direction> {
        self.dom.auto_directionality(idx)
    }
}
