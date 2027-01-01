use alloc::{vec, vec::Vec};

use crate::handle::{FIRST_GENERATION, next_generation};
use crate::space::Space;

/// Index of the root node in `nodes`.
pub(super) const ROOT: u32 = 0;

/// One stored element. Slots are addressed by stable u32 indices so that
/// `SpatialHandle` survives node moves and other slots being removed.
///
/// `alive` mirrors `value.is_some()` and is duplicated only to keep the hot
/// query path branch-free over a single bool.
pub(super) struct Slot<S: Space, T> {
    pub(super) bounds: S::Bounds,
    pub(super) value: Option<T>,
    pub(super) node: u32,
    pub(super) generation: u32,
    pub(super) alive: bool,
}

/// One node of the quadtree or octree.
///
/// `first_child == None` marks a leaf; a split node's `S::CHILDREN`
/// children sit next to each other from `first_child`. `element_slots` holds
/// slot indices (not values) so an element can move between nodes by editing
/// two `Vec<u32>`s without touching the slot's storage.
pub(super) struct Node<S: Space> {
    pub(super) bounds: S::Bounds,
    pub(super) depth: u32,
    pub(super) first_child: Option<u32>,
    pub(super) element_slots: Vec<u32>,
}

impl<S: Space> Node<S> {
    fn leaf(bounds: S::Bounds, depth: u32) -> Self {
        Self {
            bounds,
            depth,
            first_child: None,
            element_slots: Vec::new(),
        }
    }

    /// The indices of this node's children; empty for a leaf.
    pub(super) fn children(&self) -> core::ops::Range<u32> {
        match self.first_child {
            Some(first) => first..first + S::CHILDREN as u32,
            None => 0..0,
        }
    }
}

/// The bounds of child `index` of `parent`, which splits `parent` at its
/// center.
///
/// Child index encoding: bit `axis` set means the upper half on that axis.
pub(super) fn child_bounds<S: Space>(parent: &S::Bounds, index: usize) -> S::Bounds {
    let (min, center, max) = (S::min(parent), S::center(parent), S::max(parent));
    let upper = |axis: usize| index >> axis & 1 == 1;
    let low = S::point(|axis| S::coordinate(if upper(axis) { center } else { min }, axis));
    let high = S::point(|axis| S::coordinate(if upper(axis) { max } else { center }, axis));
    S::bounds(low, high)
}

/// Whether splitting `bounds` at its center divides it on some axis. On an
/// axis where the f32 center lands on the min or the max, or past them when
/// the center overflows, both children keep the parent's extent, so a box
/// with no axis left to divide would split into copies of itself.
pub(super) fn divisible<S: Space>(bounds: &S::Bounds) -> bool {
    let (min, center, max) = (S::min(bounds), S::center(bounds), S::max(bounds));
    (0..S::AXES).any(|axis| {
        let c = S::coordinate(center, axis);
        S::coordinate(min, axis) < c && c < S::coordinate(max, axis)
    })
}

/// Return the index of the unique child of `parent` that fully contains
/// `element`, or `None` if `element` reaches past `parent` or straddles the
/// center plane on any axis.
///
/// Within `parent`, "fully contains" is judged by classifying each face of
/// `element` against the parent's center on each axis. If both faces lie on
/// the same side of the center on every axis, exactly one child encloses it.
/// An element reaching past `parent`, which only the root can hold, fits no
/// child: placed in one, it would poke out of bounds that queries use to
/// skip the child.
pub(super) fn enclosing_child_index<S: Space>(parent: &S::Bounds, element: &S::Bounds) -> Option<usize> {
    let (parent_min, center, parent_max) = (S::min(parent), S::center(parent), S::max(parent));
    let (min, max) = (S::min(element), S::max(element));
    let mut index = 0;
    for axis in 0..S::AXES {
        let (low, high) = (S::coordinate(min, axis), S::coordinate(max, axis));
        if low < S::coordinate(parent_min, axis) || high > S::coordinate(parent_max, axis) {
            return None;
        }
        let c = S::coordinate(center, axis);
        if high <= c {
            continue;
        }
        if low < c {
            return None;
        }
        index |= 1 << axis;
    }
    Some(index)
}

/// Quadtree or octree storage shared across `mod.rs` and `query.rs`.
pub(super) struct RegionTree<S: Space, T> {
    pub(super) bounds: S::Bounds,
    pub(super) max_leaf_elements: u32,
    pub(super) max_depth: u32,
    pub(super) slots: Vec<Slot<S, T>>,
    pub(super) free_slots: Vec<u32>,
    pub(super) nodes: Vec<Node<S>>,
    pub(super) live: usize,
}

impl<S: Space, T: Clone> RegionTree<S, T> {
    pub(super) fn new(bounds: S::Bounds, max_leaf_elements: u32, max_depth: u32) -> Self {
        Self {
            bounds,
            max_leaf_elements,
            max_depth,
            slots: Vec::new(),
            free_slots: Vec::new(),
            nodes: vec![Node::leaf(bounds, 0)],
            live: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.live
    }

    /// Free every slot and keep its generation, so a handle from before the
    /// clear stays stale once the slot is used again.
    pub(super) fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.alive = false;
            slot.value = None;
        }
        self.free_slots.clear();
        self.free_slots.extend((0..self.slots.len() as u32).rev());
        self.nodes.clear();
        self.nodes.push(Node::leaf(self.bounds, 0));
        self.live = 0;
    }

    /// Place every live element again in a tree of one root node. The slots
    /// stay, so every handle stays good.
    pub(super) fn rebuild(&mut self) {
        self.nodes.clear();
        self.nodes.push(Node::leaf(self.bounds, 0));
        for index in 0..self.slots.len() {
            if self.slots[index].alive {
                self.place(index as u32);
            }
        }
    }

    /// Allocate a slot, returning `(slot_index, generation)`.
    fn allocate_slot(&mut self, bounds: S::Bounds, value: T) -> (u32, u32) {
        if let Some(idx) = self.free_slots.pop() {
            let slot = &mut self.slots[idx as usize];
            slot.generation = next_generation(slot.generation);
            slot.bounds = bounds;
            slot.value = Some(value);
            slot.node = ROOT;
            slot.alive = true;
            (idx, slot.generation)
        } else {
            let idx = self.slots.len() as u32;
            self.slots.push(Slot {
                bounds,
                value: Some(value),
                node: ROOT,
                generation: FIRST_GENERATION,
                alive: true,
            });
            (idx, FIRST_GENERATION)
        }
    }

    /// Insert an element and return the stable `(slot_index, generation)`.
    pub(super) fn insert(&mut self, bounds: S::Bounds, value: T) -> (u32, u32) {
        let (slot_idx, generation) = self.allocate_slot(bounds, value);
        self.place(slot_idx);
        self.live += 1;
        (slot_idx, generation)
    }

    /// Hand a slot that no node holds to the node its bounds belong in.
    fn place(&mut self, slot_idx: u32) {
        let target = self.descend_for_insert(self.slots[slot_idx as usize].bounds);
        self.slots[slot_idx as usize].node = target;
        self.nodes[target as usize].element_slots.push(slot_idx);
        self.maybe_subdivide(target);
    }

    /// Walk down from the root looking for the deepest existing node whose
    /// single child fully contains `bounds`. Stops at leaves or when the
    /// element straddles the center plane.
    fn descend_for_insert(&self, bounds: S::Bounds) -> u32 {
        let mut cur = ROOT;
        loop {
            let node = &self.nodes[cur as usize];
            let Some(first) = node.first_child else {
                return cur;
            };
            match enclosing_child_index::<S>(&node.bounds, &bounds) {
                Some(idx) => cur = first + idx as u32,
                None => return cur,
            }
        }
    }

    /// Subdivide `node_idx` if it is a leaf above the element threshold, has
    /// not yet hit `max_depth` and is [`divisible`], then subdivide each new
    /// child the same way.
    ///
    /// A child can still legitimately exceed `cap` when the elements it
    /// received all straddle its own center, or all sit at one point, so the
    /// split goes on until `max_depth`, the straddlers or f32 precision stop
    /// it. Scripts set `max_depth`, up to `u32::MAX`, so the children wait on
    /// a worklist instead of the call stack, in the order recursion would
    /// visit them.
    fn maybe_subdivide(&mut self, node_idx: u32) {
        // Inserts and moves that split nothing, the common case, allocate
        // no worklist.
        if !self.splits(node_idx) {
            return;
        }
        let mut pending = vec![node_idx];
        while let Some(node_idx) = pending.pop() {
            if !self.splits(node_idx) {
                continue;
            }
            self.split(node_idx);
            pending.extend(self.nodes[node_idx as usize].children().rev());
        }
    }

    /// Whether [`Self::maybe_subdivide`] splits `node_idx`.
    fn splits(&self, node_idx: u32) -> bool {
        let node = &self.nodes[node_idx as usize];
        node.first_child.is_none()
            && node.element_slots.len() > self.max_leaf_elements as usize
            && node.depth < self.max_depth
            && divisible::<S>(&node.bounds)
    }

    /// Split `node_idx` into `S::CHILDREN` children and redistribute its
    /// element slots.
    ///
    /// Elements that straddle the center plane on any axis stay at the
    /// parent; the others move into the single child that encloses them.
    fn split(&mut self, node_idx: u32) {
        let (bounds, depth, slots_here) = {
            let n = &mut self.nodes[node_idx as usize];
            (n.bounds, n.depth, core::mem::take(&mut n.element_slots))
        };
        let first = self.nodes.len() as u32;
        for index in 0..S::CHILDREN {
            self.nodes
                .push(Node::leaf(child_bounds::<S>(&bounds, index), depth + 1));
        }
        let mut stay_at_parent: Vec<u32> = Vec::new();
        for slot_idx in slots_here {
            let element = self.slots[slot_idx as usize].bounds;
            match enclosing_child_index::<S>(&bounds, &element) {
                Some(index) => {
                    let target = first + index as u32;
                    self.slots[slot_idx as usize].node = target;
                    self.nodes[target as usize].element_slots.push(slot_idx);
                }
                None => stay_at_parent.push(slot_idx),
            }
        }
        let parent = &mut self.nodes[node_idx as usize];
        parent.first_child = Some(first);
        parent.element_slots = stay_at_parent;
    }

    /// Remove the slot's index from its owning node's `element_slots`.
    fn detach_slot_from_node(&mut self, slot_idx: u32) {
        let node_idx = self.slots[slot_idx as usize].node as usize;
        let list = &mut self.nodes[node_idx].element_slots;
        if let Some(pos) = list.iter().position(|&i| i == slot_idx) {
            list.swap_remove(pos);
        }
    }

    /// The live slot behind `(index, generation)`, or `None` for a stale
    /// handle.
    fn live_slot(&self, index: u32, generation: u32) -> Option<&Slot<S, T>> {
        self.slots
            .get(index as usize)
            .filter(|slot| slot.alive && slot.generation == generation)
    }

    /// Remove the element behind `(index, generation)`. Returns the value if
    /// the handle is current, `None` otherwise.
    pub(super) fn remove(&mut self, index: u32, generation: u32) -> Option<T> {
        self.live_slot(index, generation)?;
        self.detach_slot_from_node(index);
        let slot = &mut self.slots[index as usize];
        slot.alive = false;
        let value = slot.value.take();
        self.free_slots.push(index);
        self.live -= 1;
        value
    }

    /// Update the bounds of an existing element; `false` when the handle is
    /// stale.
    pub(super) fn update(&mut self, index: u32, generation: u32, new_bounds: S::Bounds) -> bool {
        let Some(slot) = self.live_slot(index, generation) else {
            return false;
        };
        let old_node = slot.node;
        self.slots[index as usize].bounds = new_bounds;
        let target = self.descend_for_insert(new_bounds);
        if target != old_node {
            self.detach_slot_from_node(index);
            self.slots[index as usize].node = target;
            self.nodes[target as usize].element_slots.push(index);
            self.maybe_subdivide(target);
        }
        true
    }
}

#[cfg(test)]
#[path = "../tests/spatial_map/tree/mod.rs"]
mod tests;
