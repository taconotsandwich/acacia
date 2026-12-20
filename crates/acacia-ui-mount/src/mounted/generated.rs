//! The boxes the runtime derives, and everything it owns of them.
//!
//! A derived box is a box a rule asks for on an element -- `::before` and
//! `::after` -- rather than a node the document holds. The distinction is the
//! point: a derived box has a style, a place in the layout tree and a place in
//! the draw order, and it has none of the things a node has. It is not in
//! `document.dom.nodes`, no index walks to it, no handle names it, no query
//! answers with it, and nothing a binding or an extension addresses can reach
//! it. Only its owner can, and only through this module.
//!
//! What decides a box exists is its own `content`: a style whose content is
//! `None` is no box at all. What the box holds is that same value, so a box is
//! also a piece of text, measured, shaped and drawn like any other -- but one
//! that belongs to its owner rather than to a node of its own, which is why
//! its shape is kept here instead of in the instance's shaped-text table.

use std::collections::HashMap;

use acacia_ui_layout::{DirtyFlags, computed_to_taffy, establishes_fixed_containing_block};
use acacia_ui_style::{ComputedStyle, PseudoElement, damage_between};
use acacia_ui_text::ShapedText;

use super::MountedUIInstance;
use crate::canvas_state::TextMeasureKey;

/// One derived box.
pub struct GeneratedBox {
    /// The box's own computed style. It inherits from its owner and holds the
    /// `content` that is the reason the box exists.
    pub computed_style: ComputedStyle,
    /// The box's node in the layout tree, a child of its owner's node.
    pub taffy_node: taffy::NodeId,
    /// The box's text, shaped at the width the last layout gave it. `None`
    /// until a layout with a font system behind it has shaped it.
    pub shaped: Option<ShapedText>,
    /// What [`Self::shaped`] was shaped from: text, font, width and everything
    /// else that decides where the glyphs land. A box whose key is unchanged
    /// is not shaped again.
    pub shape_key: Option<TextMeasureKey>,
    /// The shape whose glyphs already have atlas regions and the UVs those
    /// imply, so a box is placed in the atlas once per shape.
    pub(crate) atlas_key: Option<TextMeasureKey>,
}

/// Every derived box of one mounted document, keyed by the node it belongs to
/// and the slot it fills.
///
/// That pair is the whole identity of a derived box, and it is deliberately not
/// a [`acacia_ui_api::UIElementId`]: a handle names a document node, no
/// document node is ever a derived box, and neither identity converts into the
/// other. The store is empty for a document no rule derives a box in, which is
/// every document until pseudo elements become authorable.
#[derive(Default)]
pub struct GeneratedBoxes {
    boxes: HashMap<(u32, PseudoElement), GeneratedBox>,
    /// Which derived box each layout node is.
    ///
    /// Taffy hands a measure hook a layout node and the context that node
    /// carries, and the context a derived box carries is its owner's index --
    /// which alone cannot say whether the node is the owner or a box of it.
    /// This is the other half of that answer, and the only reason it exists.
    at_node: HashMap<taffy::NodeId, (u32, PseudoElement)>,
}

impl GeneratedBoxes {
    /// The box at one slot of one owner, when there is one.
    pub fn get(&self, owner: u32, slot: PseudoElement) -> Option<&GeneratedBox> {
        self.boxes.get(&(owner, slot))
    }

    /// The derived box one layout node is, when it is one.
    pub(crate) fn at_layout_node(&self, node: taffy::NodeId) -> Option<&GeneratedBox> {
        self.boxes.get(self.at_node.get(&node)?)
    }

    /// Every derived box, for a pass that has something to do to all of them.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&(u32, PseudoElement), &mut GeneratedBox)> {
        self.boxes.iter_mut()
    }

    /// Drop every derived box.
    ///
    /// A derived box holds a layout node, so a rebuild of the layout tree
    /// leaves every one of them naming a node that is gone. They are derived
    /// from styles that are about to be resolved again, so dropping them is
    /// all that is needed: the next style pass derives them afresh.
    pub fn clear(&mut self) {
        self.boxes.clear();
        self.at_node.clear();
    }

    /// Drop every derived box owned by `owner`, detaching and removing its layout nodes.
    pub(crate) fn remove_owner(
        &mut self,
        layout_tree: &mut acacia_ui_layout::LayoutTree,
        owner: u32,
        owner_taffy: Option<taffy::NodeId>,
    ) {
        for slot in [PseudoElement::Before, PseudoElement::After] {
            if let Some(existing) = self.boxes.remove(&(owner, slot)) {
                if let Some(parent) = layout_tree.parent(existing.taffy_node).or(owner_taffy) {
                    layout_tree.remove_child(parent, existing.taffy_node);
                }
                layout_tree.remove_node(existing.taffy_node);
                self.at_node.remove(&existing.taffy_node);
            }
        }
    }

    /// Put `owner`'s derived boxes around `children`.
    ///
    /// Whoever rebuilds an owner's layout children rebuilds them from the
    /// document, which says nothing about derived boxes; this is what puts
    /// them back, in the places their slots name.
    pub(crate) fn bracket(&self, owner: u32, children: &mut Vec<taffy::NodeId>) {
        if let Some(before) = self.get(owner, PseudoElement::Before) {
            children.insert(0, before.taffy_node);
        }
        if let Some(after) = self.get(owner, PseudoElement::After) {
            children.push(after.taffy_node);
        }
    }
}

impl MountedUIInstance {
    /// Make the derived box at `slot` on `owner` be what `style` says, and
    /// report whether that changed anything.
    ///
    /// `style` is the box's own computed style, or `None` when no rule derives
    /// a box there; a style whose `content` is `None` says the same thing. A
    /// box that should not exist is taken out of the layout tree and dropped,
    /// one that should is created as the first or last child of its owner, and
    /// one that already exists is restyled in place. The owner carries the
    /// damage either way: a box appearing or leaving is a child of the owner
    /// appearing or leaving, and a restyle costs what the changed longhands
    /// declare.
    pub(super) fn reconcile_generated_box_slot(
        &mut self,
        owner: u32,
        slot: PseudoElement,
        style: Option<ComputedStyle>,
    ) -> bool {
        let wanted = style
            .filter(|style| style.content.derives_box())
            // Only an element owns derived boxes. A text run is content
            // itself, so there is no box of its own for one to sit inside.
            .filter(|_| self.dom.nodes[owner as usize].is_element());
        match (self.generated.boxes.remove(&(owner, slot)), wanted) {
            (None, None) => false,
            (Some(existing), None) => {
                if let Some(parent) = self
                    .layout_tree
                    .parent(existing.taffy_node)
                    .or(self.nodes[owner as usize].taffy_node)
                {
                    self.layout_tree.remove_child(parent, existing.taffy_node);
                }
                self.layout_tree.remove_node(existing.taffy_node);
                self.generated.at_node.remove(&existing.taffy_node);
                self.mark_dirty_slot(owner, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
                true
            }
            (None, Some(computed_style)) => {
                let Some(parent) = self.nodes[owner as usize].taffy_node else {
                    return false;
                };
                // `::before` is the first box inside its owner and `::after`
                // the last, so the owner's own children keep the order the
                // document gave them and the derived ones bracket them. A slot
                // that is no box has no place among them and derives nothing.
                let Some(index) = slot.box_index() else {
                    return false;
                };
                let taffy_node = self.layout_tree.add_node(computed_to_taffy(&computed_style), owner);
                self.layout_tree.set_establishes_fixed_containing_block(
                    taffy_node,
                    establishes_fixed_containing_block(&computed_style),
                );
                self.layout_tree.insert_child_at(parent, index, taffy_node);
                self.generated.at_node.insert(taffy_node, (owner, slot));
                self.generated.boxes.insert(
                    (owner, slot),
                    GeneratedBox {
                        computed_style,
                        taffy_node,
                        shaped: None,
                        shape_key: None,
                        atlas_key: None,
                    },
                );
                self.mark_dirty_slot(owner, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
                true
            }
            (Some(existing), Some(computed_style)) => {
                let changed = existing.computed_style != computed_style;
                if changed {
                    // `content` states its own damage on its registry row, so
                    // a box holding different text is laid out and drawn again
                    // for the same reason a differently sized one is.
                    let damage = DirtyFlags::from(damage_between(&existing.computed_style, &computed_style));
                    self.layout_tree
                        .set_style(existing.taffy_node, computed_to_taffy(&computed_style));
                    self.layout_tree.set_establishes_fixed_containing_block(
                        existing.taffy_node,
                        establishes_fixed_containing_block(&computed_style),
                    );
                    self.mark_dirty_slot(owner, damage);
                }
                self.generated.boxes.insert(
                    (owner, slot),
                    GeneratedBox {
                        computed_style,
                        ..existing
                    },
                );
                changed
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/generated/mod.rs"]
mod tests;
