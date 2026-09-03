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
//! `None` is no box at all. Nothing computes a content yet -- no selector
//! parses a pseudo element -- so no document has a derived box, and the
//! machinery below is what the commit that makes them authorable plugs into.

use std::collections::HashMap;

use acacia_ui_layout::{computed_to_taffy, DirtyFlags};
use acacia_ui_style::{damage_between, ComputedStyle, GeneratedContent, PseudoElement};

use super::MountedUiInstance;

/// One derived box.
pub(crate) struct GeneratedBox {
    /// The box's own computed style. It inherits from its owner and holds the
    /// `content` that is the reason the box exists.
    pub(crate) computed_style: ComputedStyle,
    /// The box's node in the layout tree, a child of its owner's node.
    pub(crate) taffy_node: taffy::NodeId,
}

/// Every derived box of one mounted document, keyed by the node it belongs to
/// and the slot it fills.
///
/// That pair is the whole identity of a derived box, and it is deliberately not
/// a [`acacia_ui_api::UiElementId`]: a handle names a document node, no
/// document node is ever a derived box, and neither identity converts into the
/// other. The store is empty for a document no rule derives a box in, which is
/// every document until pseudo elements become authorable.
#[derive(Default)]
pub(crate) struct GeneratedBoxes {
    boxes: HashMap<(u32, PseudoElement), GeneratedBox>,
}

impl GeneratedBoxes {
    /// The box at one slot of one owner, when there is one.
    pub(crate) fn get(&self, owner: u32, slot: PseudoElement) -> Option<&GeneratedBox> {
        self.boxes.get(&(owner, slot))
    }
}

impl MountedUiInstance {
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
    pub(crate) fn reconcile_generated_box(
        &mut self,
        owner: u32,
        slot: PseudoElement,
        style: Option<ComputedStyle>,
    ) -> bool {
        let wanted = style
            .filter(|style| style.content != GeneratedContent::None)
            // Only an element owns derived boxes. A text run is content
            // itself, so there is no box of its own for one to sit inside.
            .filter(|_| self.document.dom.nodes[owner as usize].is_element());
        match (self.generated.boxes.remove(&(owner, slot)), wanted) {
            (None, None) => false,
            (Some(existing), None) => {
                if let Some(parent) = self.nodes[owner as usize].taffy_node {
                    self.layout_tree.remove_child(parent, existing.taffy_node);
                }
                self.layout_tree.remove_node(existing.taffy_node);
                self.mark_dirty(owner, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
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
                let taffy_node = self
                    .layout_tree
                    .add_node(computed_to_taffy(&computed_style), owner);
                self.layout_tree.insert_child_at(parent, index, taffy_node);
                self.generated.boxes.insert(
                    (owner, slot),
                    GeneratedBox {
                        computed_style,
                        taffy_node,
                    },
                );
                self.mark_dirty(owner, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
                true
            }
            (Some(existing), Some(computed_style)) => {
                let changed = existing.computed_style != computed_style;
                if changed {
                    let mut damage =
                        DirtyFlags::from(damage_between(&existing.computed_style, &computed_style));
                    // `content` is the one thing about a derived box that is
                    // not a longhand of its owner's style, so what it costs is
                    // stated here: different content is a different box.
                    if existing.computed_style.content != computed_style.content {
                        damage |= DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY;
                    }
                    self.layout_tree
                        .set_style(existing.taffy_node, computed_to_taffy(&computed_style));
                    self.mark_dirty(owner, damage);
                }
                self.generated.boxes.insert(
                    (owner, slot),
                    GeneratedBox {
                        computed_style,
                        taffy_node: existing.taffy_node,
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
