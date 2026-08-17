use glam::Vec3;

use crate::aabb::Aabb3D;

use super::SpatialMapConfig;

/// Index of the root octant in `octants`.
pub(super) const ROOT: u32 = 0;

/// One stored element. Slots are addressed by stable u32 indices so that
/// `SpatialHandle` survives octant moves and other slots being removed.
///
/// `alive` mirrors `value.is_some()` and is duplicated only to keep the hot
/// query path branch-free over a single bool.
#[derive(Clone, Debug)]
pub(super) struct Slot<T> {
    pub(super) aabb: Aabb3D,
    pub(super) value: Option<T>,
    pub(super) octant: u32,
    pub(super) generation: u32,
    pub(super) alive: bool,
}

/// One node in the octree.
///
/// `children == None` marks a leaf. `element_slots` holds slot indices
/// (not values) so an element can move between octants by editing two
/// `Vec<u32>`s without touching the slot's storage.
#[derive(Clone, Debug)]
pub(super) struct Octant {
    pub(super) bounds: Aabb3D,
    pub(super) depth: u32,
    pub(super) children: Option<[u32; 8]>,
    pub(super) element_slots: Vec<u32>,
}

impl Octant {
    pub(super) fn leaf(bounds: Aabb3D, depth: u32) -> Self {
        Self {
            bounds,
            depth,
            children: None,
            element_slots: Vec::new(),
        }
    }

    pub(super) fn is_leaf(&self) -> bool {
        self.children.is_none()
    }
}

/// Compute the 8 child bounds by splitting `parent` at its center.
///
/// Child index encoding: bit 0 = +x half, bit 1 = +y half, bit 2 = +z half.
pub(super) fn child_bounds(parent: &Aabb3D) -> [Aabb3D; 8] {
    let c = parent.center();
    let mn = parent.min;
    let mx = parent.max;
    [
        Aabb3D::from_min_max(Vec3::new(mn.x, mn.y, mn.z), Vec3::new(c.x, c.y, c.z)),
        Aabb3D::from_min_max(Vec3::new(c.x, mn.y, mn.z), Vec3::new(mx.x, c.y, c.z)),
        Aabb3D::from_min_max(Vec3::new(mn.x, c.y, mn.z), Vec3::new(c.x, mx.y, c.z)),
        Aabb3D::from_min_max(Vec3::new(c.x, c.y, mn.z), Vec3::new(mx.x, mx.y, c.z)),
        Aabb3D::from_min_max(Vec3::new(mn.x, mn.y, c.z), Vec3::new(c.x, c.y, mx.z)),
        Aabb3D::from_min_max(Vec3::new(c.x, mn.y, c.z), Vec3::new(mx.x, c.y, mx.z)),
        Aabb3D::from_min_max(Vec3::new(mn.x, c.y, c.z), Vec3::new(c.x, mx.y, mx.z)),
        Aabb3D::from_min_max(Vec3::new(c.x, c.y, c.z), Vec3::new(mx.x, mx.y, mx.z)),
    ]
}

/// Return the index of the unique child of `parent` that fully contains
/// `element`, or `None` if `element` straddles the center plane on any axis.
///
/// "Fully contains" is judged by classifying each face of `element` against the
/// parent's center on each axis. If both `element.min` and `element.max` lie on
/// the same side of the center on every axis, exactly one child encloses it.
pub(super) fn enclosing_child_index(parent: &Aabb3D, element: &Aabb3D) -> Option<usize> {
    let c = parent.center();
    let x = side(element.min.x, element.max.x, c.x)?;
    let y = side(element.min.y, element.max.y, c.y)?;
    let z = side(element.min.z, element.max.z, c.z)?;
    Some(x | (y << 1) | (z << 2))
}

#[inline]
fn side(min: f32, max: f32, center: f32) -> Option<usize> {
    if max <= center {
        Some(0)
    } else if min >= center {
        Some(1)
    } else {
        None
    }
}

/// Octree storage shared across `mod.rs` and `query.rs`.
pub(super) struct Octree<T> {
    pub(super) config: SpatialMapConfig,
    pub(super) slots: Vec<Slot<T>>,
    pub(super) free_slots: Vec<u32>,
    pub(super) octants: Vec<Octant>,
    pub(super) live: usize,
}

impl<T: Clone> Octree<T> {
    pub(super) fn new(config: SpatialMapConfig) -> Self {
        let root = Octant::leaf(config.bounds, 0);
        Self {
            config,
            slots: Vec::new(),
            free_slots: Vec::new(),
            octants: vec![root],
            live: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.live
    }

    pub(super) fn clear(&mut self) {
        let bounds = self.config.bounds;
        self.slots.clear();
        self.free_slots.clear();
        self.octants.clear();
        self.octants.push(Octant::leaf(bounds, 0));
        self.live = 0;
    }

    /// Allocate a slot, returning `(slot_index, generation)`.
    fn allocate_slot(&mut self, aabb: Aabb3D, value: T) -> (u32, u32) {
        if let Some(idx) = self.free_slots.pop() {
            let slot = &mut self.slots[idx as usize];
            slot.generation = slot.generation.wrapping_add(1);
            slot.aabb = aabb;
            slot.value = Some(value);
            slot.octant = ROOT;
            slot.alive = true;
            (idx, slot.generation)
        } else {
            let idx = self.slots.len() as u32;
            self.slots.push(Slot {
                aabb,
                value: Some(value),
                octant: ROOT,
                generation: 0,
                alive: true,
            });
            (idx, 0)
        }
    }

    /// Insert an element and return the stable `(slot_index, generation)`.
    pub(super) fn insert(&mut self, aabb: Aabb3D, value: T) -> (u32, u32) {
        let (slot_idx, generation) = self.allocate_slot(aabb, value);
        let target = self.descend_for_insert(ROOT, aabb);
        self.slots[slot_idx as usize].octant = target;
        self.octants[target as usize].element_slots.push(slot_idx);
        self.live += 1;
        self.maybe_subdivide(target);
        (slot_idx, generation)
    }

    /// Walk down from `start` looking for the deepest existing octant whose
    /// single child fully contains `aabb`. Stops at leaves or when the element
    /// straddles the center plane.
    fn descend_for_insert(&self, start: u32, aabb: Aabb3D) -> u32 {
        let mut cur = start;
        loop {
            let octant = &self.octants[cur as usize];
            let Some(children) = octant.children else {
                return cur;
            };
            match enclosing_child_index(&octant.bounds, &aabb) {
                Some(idx) => cur = children[idx],
                None => return cur,
            }
        }
    }

    /// Subdivide `octant_idx` if it is a leaf above the element threshold and
    /// has not yet hit `max_depth`.
    fn maybe_subdivide(&mut self, octant_idx: u32) {
        let cap = self.config.max_leaf_elements as usize;
        let max_depth = self.config.max_depth;
        let (depth, count, is_leaf) = {
            let o = &self.octants[octant_idx as usize];
            (o.depth, o.element_slots.len(), o.is_leaf())
        };
        if !is_leaf || count <= cap || depth >= max_depth {
            return;
        }
        self.split(octant_idx);
        // After splitting, a child can still legitimately exceed `cap` when an
        // element straddles all 8 children. Recurse only into children that
        // received enough elements to warrant another split, but the per-call
        // straddle case will stop it the next iteration.
        let children = self.octants[octant_idx as usize]
            .children
            .expect("just split");
        for child in children {
            self.maybe_subdivide(child);
        }
    }

    /// Split `octant_idx` into 8 children and redistribute its element slots.
    ///
    /// Elements that straddle the center plane on any axis stay at the parent;
    /// the others move into the single child that encloses them.
    fn split(&mut self, octant_idx: u32) {
        let (bounds, depth, slots_here) = {
            let o = &mut self.octants[octant_idx as usize];
            let taken = std::mem::take(&mut o.element_slots);
            (o.bounds, o.depth, taken)
        };
        let children_bounds = child_bounds(&bounds);
        let mut child_indices = [0u32; 8];
        for (i, b) in children_bounds.iter().enumerate() {
            let new_idx = self.octants.len() as u32;
            self.octants.push(Octant::leaf(*b, depth + 1));
            child_indices[i] = new_idx;
        }
        // Now classify every previously-stored slot against the children.
        let mut stay_at_parent: Vec<u32> = Vec::new();
        for slot_idx in slots_here {
            let aabb = self.slots[slot_idx as usize].aabb;
            match enclosing_child_index(&bounds, &aabb) {
                Some(child_local) => {
                    let target = child_indices[child_local];
                    self.slots[slot_idx as usize].octant = target;
                    self.octants[target as usize].element_slots.push(slot_idx);
                }
                None => {
                    self.slots[slot_idx as usize].octant = octant_idx;
                    stay_at_parent.push(slot_idx);
                }
            }
        }
        let parent = &mut self.octants[octant_idx as usize];
        parent.children = Some(child_indices);
        parent.element_slots = stay_at_parent;
    }

    /// Remove the slot's index from its owning octant's `element_slots`.
    fn detach_slot_from_octant(&mut self, slot_idx: u32) {
        let octant_idx = self.slots[slot_idx as usize].octant as usize;
        let list = &mut self.octants[octant_idx].element_slots;
        if let Some(pos) = list.iter().position(|&i| i == slot_idx) {
            list.swap_remove(pos);
        }
    }

    /// Remove the element behind `(index, generation)`. Returns the value if
    /// the handle is current, `None` otherwise.
    pub(super) fn remove(&mut self, index: u32, generation: u32) -> Option<T> {
        let slot_pos = index as usize;
        let slot = self.slots.get(slot_pos)?;
        if !slot.alive || slot.generation != generation {
            return None;
        }
        self.detach_slot_from_octant(index);
        let slot = &mut self.slots[slot_pos];
        slot.alive = false;
        let value = slot.value.take();
        self.free_slots.push(index);
        self.live -= 1;
        value
    }

    /// Update the AABB of an existing element. Silent no-op for stale handles.
    pub(super) fn update(&mut self, index: u32, generation: u32, new_aabb: Aabb3D) {
        let slot_pos = index as usize;
        let Some(slot) = self.slots.get(slot_pos) else {
            return;
        };
        if !slot.alive || slot.generation != generation {
            return;
        }
        let old_octant = slot.octant;
        self.slots[slot_pos].aabb = new_aabb;
        // Fast path: still fits in the current octant's bounds and would
        // descend no further. Re-running `descend_for_insert` from the current
        // octant catches the case where the new AABB now fits a child.
        let target = self.descend_for_insert(ROOT, new_aabb);
        if target == old_octant {
            return;
        }
        self.detach_slot_from_octant(index);
        self.slots[slot_pos].octant = target;
        self.octants[target as usize].element_slots.push(index);
        self.maybe_subdivide(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enclosing_child_picks_corner_octants() {
        let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
        let a = Aabb3D::from_min_max(Vec3::new(-0.9, -0.9, -0.9), Vec3::new(-0.1, -0.1, -0.1));
        assert_eq!(enclosing_child_index(&parent, &a), Some(0));
        let h = Aabb3D::from_min_max(Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.9, 0.9, 0.9));
        assert_eq!(enclosing_child_index(&parent, &h), Some(7));
    }

    #[test]
    fn enclosing_child_rejects_straddlers() {
        let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
        let crosses_x =
            Aabb3D::from_min_max(Vec3::new(-0.5, -0.5, -0.5), Vec3::new(0.5, -0.1, -0.1));
        assert!(enclosing_child_index(&parent, &crosses_x).is_none());
    }

    #[test]
    fn enclosing_child_touches_center_resolves_left() {
        let parent = Aabb3D::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
        // max.x == center -> goes into the negative-x half.
        let touch = Aabb3D::from_min_max(Vec3::new(-0.5, -0.5, -0.5), Vec3::new(0.0, -0.1, -0.1));
        assert_eq!(enclosing_child_index(&parent, &touch), Some(0));
    }

    #[test]
    fn child_bounds_cover_parent_disjointly() {
        let parent = Aabb3D::from_min_max(Vec3::splat(-2.0), Vec3::splat(2.0));
        let cs = child_bounds(&parent);
        let mut sum_vol = 0.0;
        for c in &cs {
            assert!(c.min.cmpge(parent.min).all());
            assert!(c.max.cmple(parent.max).all());
            sum_vol += c.volume();
        }
        assert!((sum_vol - parent.volume()).abs() < 1e-4);
    }
}
