//! The visual order a box's children are traversed in.
//!
//! CSS `order` moves a flex or grid item among its siblings without moving it
//! in the document. The traversal it produces is derived once, here, and
//! layout, paint and hit testing all walk that same list. The document's own
//! child list keeps the authored order, which is what document queries,
//! structural selectors, accessibility defaults and serialization read.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ui_style::{ComputedStyle, Display};

/// Whether a box lays its children out as flex or grid items, which is what
/// gives their `order` a meaning. A child of any other box keeps its source
/// position, exactly as CSS defines the property.
pub fn orders_children(style: &ComputedStyle) -> bool {
    matches!(
        style.display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    )
}

/// Every box whose visual child order differs from its source order.
///
/// Absence means "walk the document's own children", so a document that never
/// writes `order` carries no table at all.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VisualOrder {
    reordered: HashMap<Entity, Vec<Entity>>,
}

impl VisualOrder {
    /// Derive `parent`'s traversal from its children's `order`, and report
    /// whether it differs from the traversal recorded before.
    ///
    /// The sort is stable, so items sharing an `order` keep their relative
    /// source positions and the traversal is `(order, source index)`.
    pub fn record(
        &mut self,
        parent: Entity,
        parent_style: &ComputedStyle,
        children: &[Entity],
        order_of: impl Fn(Entity) -> i32,
    ) -> bool {
        match derive(parent_style, children, order_of) {
            Some(order) => {
                let changed = self.reordered.get(&parent) != Some(&order);
                self.reordered.insert(parent, order);
                changed
            }
            None => self.reordered.remove(&parent).is_some(),
        }
    }

    /// Record an explicit visual child order for `parent`, reporting whether
    /// it differs from the traversal recorded before.
    pub fn record_explicit(&mut self, parent: Entity, order: Option<Vec<Entity>>) -> bool {
        match order {
            Some(order) => {
                let changed = self.reordered.get(&parent) != Some(&order);
                self.reordered.insert(parent, order);
                changed
            }
            None => self.reordered.remove(&parent).is_some(),
        }
    }

    /// `parent`'s children in visual order: its derived traversal when it has
    /// one, otherwise the source order it was handed.
    pub fn children<'a>(&'a self, parent: Entity, source: &'a [Entity]) -> &'a [Entity] {
        match self.reordered.get(&parent) {
            Some(order) => order,
            None => source,
        }
    }

    /// Whether every box's visual order is its source order.
    pub fn is_empty(&self) -> bool {
        self.reordered.is_empty()
    }

    /// Forget every derived traversal.
    pub fn clear(&mut self) {
        self.reordered.clear();
    }
}

/// `children` in `(order, source index)` order, or `None` when that is the
/// order they are already in.
///
/// A sequence whose `order` values never decrease is its own stable sort, so
/// the common case answers without building a list.
fn derive(parent_style: &ComputedStyle, children: &[Entity], order_of: impl Fn(Entity) -> i32) -> Option<Vec<Entity>> {
    if !orders_children(parent_style) || children.len() < 2 {
        return None;
    }
    if children.windows(2).all(|pair| order_of(pair[0]) <= order_of(pair[1])) {
        return None;
    }
    let mut ordered = children.to_vec();
    ordered.sort_by_key(|child| order_of(*child));
    Some(ordered)
}

#[cfg(test)]
#[path = "tests/order/mod.rs"]
mod tests;
