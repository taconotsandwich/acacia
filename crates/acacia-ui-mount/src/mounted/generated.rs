//! The boxes the runtime derives for `::before` and `::after`.
//!
//! A derived box has a style, an anonymous layout node in `LayoutTree`, and a
//! place in draw order, without spawning an ECS element entity.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::ShapedText;
use acacia_ui_layout::{DirtyFlags, computed_to_taffy, establishes_fixed_containing_block};
use acacia_ui_style::{ComputedStyle, PseudoElement, damage_between};

use super::MountedUIInstance;
use crate::canvas_state::TextMeasureKey;
use crate::components::{UIElement, UILayoutState};

/// One derived `::before` or `::after` box.
pub struct GeneratedBox {
    /// The box's own computed style.
    pub computed_style: ComputedStyle,
    /// Anonymous layout node in the canvas's `LayoutTree`.
    pub taffy_node: taffy::NodeId,
    /// The box's text, shaped at its final layout width.
    pub shaped: Option<ShapedText>,
    /// Cache key that produced [`Self::shaped`].
    pub shape_key: Option<TextMeasureKey>,
    /// Cache key whose glyphs have already been placed in the atlas.
    pub(crate) atlas_key: Option<TextMeasureKey>,
}

/// Every derived box of one mounted document, keyed by `(owner_entity, slot)`.
#[derive(Default)]
pub struct GeneratedBoxes {
    boxes: HashMap<(Entity, PseudoElement), GeneratedBox>,
    at_node: HashMap<taffy::NodeId, (Entity, PseudoElement)>,
}

impl GeneratedBoxes {
    /// The box at one slot of one owner, when there is one.
    pub fn get(&self, owner: Entity, slot: PseudoElement) -> Option<&GeneratedBox> {
        self.boxes.get(&(owner, slot))
    }

    /// The derived box one layout node is, when it is one.
    pub(crate) fn at_layout_node(&self, node: taffy::NodeId) -> Option<&GeneratedBox> {
        self.boxes.get(self.at_node.get(&node)?)
    }

    /// Every derived box, for a pass that visits all of them.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&(Entity, PseudoElement), &mut GeneratedBox)> {
        self.boxes.iter_mut()
    }

    /// Drop every derived box.
    pub fn clear(&mut self) {
        self.boxes.clear();
        self.at_node.clear();
    }

    /// Drop every derived box owned by `owner`, detaching and removing its
    /// anonymous layout nodes.
    pub(crate) fn remove_owner(
        &mut self,
        layout_tree: &mut acacia_ui_layout::LayoutTree,
        owner: Entity,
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
    pub(crate) fn bracket(&self, owner: Entity, children: &mut Vec<taffy::NodeId>) {
        if let Some(before) = self.get(owner, PseudoElement::Before) {
            children.insert(0, before.taffy_node);
        }
        if let Some(after) = self.get(owner, PseudoElement::After) {
            children.push(after.taffy_node);
        }
    }
}

impl MountedUIInstance {
    /// Reconcile the derived box at `(owner, slot)` with `style`, reporting
    /// whether it changed.
    pub fn reconcile_generated_box(
        &mut self,
        world: &mut World,
        owner: Entity,
        slot: PseudoElement,
        style: Option<ComputedStyle>,
    ) -> bool {
        let is_element = world.get::<UIElement>(owner).is_some();
        let owner_taffy = world.get::<UILayoutState>(owner).and_then(|l| l.taffy_node);
        let (changed, damage) = self.reconcile_generated_box_inner(owner, is_element, owner_taffy, slot, style);
        if let Some(damage) = damage {
            self.mark_dirty_slot(world, owner, damage);
        }
        if changed {
            self.marks.restacked();
        }
        changed
    }

    fn reconcile_generated_box_inner(
        &mut self,
        owner: Entity,
        is_element: bool,
        owner_taffy: Option<taffy::NodeId>,
        slot: PseudoElement,
        style: Option<ComputedStyle>,
    ) -> (bool, Option<DirtyFlags>) {
        let wanted = style.filter(|style| style.content.derives_box()).filter(|_| is_element);
        match (self.generated.boxes.remove(&(owner, slot)), wanted) {
            (None, None) => (false, None),
            (Some(existing), None) => {
                if let Some(parent) = self.layout_tree.parent(existing.taffy_node).or(owner_taffy) {
                    self.layout_tree.remove_child(parent, existing.taffy_node);
                }
                self.layout_tree.remove_node(existing.taffy_node);
                self.generated.at_node.remove(&existing.taffy_node);
                (true, Some(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY))
            }
            (None, Some(computed_style)) => {
                let Some(parent) = owner_taffy else {
                    return (false, None);
                };
                let Some(index) = slot.box_index() else {
                    return (false, None);
                };
                let taffy_node = self
                    .layout_tree
                    .add_anonymous_node(computed_to_taffy(&computed_style), owner);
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
                (true, Some(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY))
            }
            (Some(existing), Some(computed_style)) => {
                let changed = existing.computed_style != computed_style;
                let damage = if changed {
                    let damage = DirtyFlags::from(damage_between(&existing.computed_style, &computed_style));
                    self.layout_tree
                        .set_style(existing.taffy_node, computed_to_taffy(&computed_style));
                    self.layout_tree.set_establishes_fixed_containing_block(
                        existing.taffy_node,
                        establishes_fixed_containing_block(&computed_style),
                    );
                    Some(damage)
                } else {
                    None
                };
                self.generated.boxes.insert(
                    (owner, slot),
                    GeneratedBox {
                        computed_style,
                        ..existing
                    },
                );
                (changed, damage)
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/generated/mod.rs"]
mod tests;
