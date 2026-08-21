use alloc::vec::Vec;
use glam::Vec3;
use smallvec::SmallVec;

use crate::aabb::{Aabb3D, Frustum};

use super::octree::{Octree, ROOT};

pub(super) fn collect_aabb<'a, T: Clone>(tree: &'a Octree<T>, query: Aabb3D, out: &mut Vec<&'a T>) {
    // Root may hold elements whose AABBs lie outside its own bounds (the
    // out-of-bounds insertion path), so it cannot be bounds-culled.
    visit_aabb(tree, ROOT, query, out, true);
}

fn visit_aabb<'a, T: Clone>(
    tree: &'a Octree<T>,
    octant_idx: u32,
    query: Aabb3D,
    out: &mut Vec<&'a T>,
    is_root: bool,
) {
    let octant = &tree.octants[octant_idx as usize];
    if !is_root && !octant.bounds.intersects(&query) {
        return;
    }
    for &slot_idx in &octant.element_slots {
        let slot = &tree.slots[slot_idx as usize];
        if !slot.alive {
            continue;
        }
        if slot.aabb.intersects(&query) {
            if let Some(v) = slot.value.as_ref() {
                out.push(v);
            }
        }
    }
    if let Some(children) = octant.children {
        for child in children {
            visit_aabb(tree, child, query, out, false);
        }
    }
}

pub(super) fn collect_sphere<'a, T: Clone>(
    tree: &'a Octree<T>,
    center: Vec3,
    radius: f32,
    out: &mut Vec<&'a T>,
) {
    if radius < 0.0 {
        return;
    }
    visit_sphere(tree, ROOT, center, radius, out, true);
}

fn visit_sphere<'a, T: Clone>(
    tree: &'a Octree<T>,
    octant_idx: u32,
    center: Vec3,
    radius: f32,
    out: &mut Vec<&'a T>,
    is_root: bool,
) {
    let octant = &tree.octants[octant_idx as usize];
    if !is_root && !octant.bounds.intersects_sphere(center, radius) {
        return;
    }
    for &slot_idx in &octant.element_slots {
        let slot = &tree.slots[slot_idx as usize];
        if !slot.alive {
            continue;
        }
        if slot.aabb.intersects_sphere(center, radius) {
            if let Some(v) = slot.value.as_ref() {
                out.push(v);
            }
        }
    }
    if let Some(children) = octant.children {
        for child in children {
            visit_sphere(tree, child, center, radius, out, false);
        }
    }
}

pub(super) fn collect_frustum<'a, T: Clone>(
    tree: &'a Octree<T>,
    frustum: &Frustum,
    out: &mut Vec<&'a T>,
) {
    visit_frustum(tree, ROOT, frustum, out, true);
}

fn visit_frustum<'a, T: Clone>(
    tree: &'a Octree<T>,
    octant_idx: u32,
    frustum: &Frustum,
    out: &mut Vec<&'a T>,
    is_root: bool,
) {
    let octant = &tree.octants[octant_idx as usize];
    if !is_root && !frustum.intersects_aabb(&octant.bounds) {
        return;
    }
    for &slot_idx in &octant.element_slots {
        let slot = &tree.slots[slot_idx as usize];
        if !slot.alive {
            continue;
        }
        if frustum.intersects_aabb(&slot.aabb) {
            if let Some(v) = slot.value.as_ref() {
                out.push(v);
            }
        }
    }
    if let Some(children) = octant.children {
        for child in children {
            visit_frustum(tree, child, frustum, out, false);
        }
    }
}

/// Collect references into an inline-backed SmallVec for the iterator-returning
/// query APIs. Matches the pattern used by Phase 3's `within_radius`.
pub(super) fn collect_aabb_smallvec<T: Clone>(
    tree: &Octree<T>,
    query: Aabb3D,
) -> SmallVec<[&T; 8]> {
    let mut buf: Vec<&T> = Vec::new();
    collect_aabb(tree, query, &mut buf);
    SmallVec::from_vec(buf)
}

pub(super) fn collect_sphere_smallvec<T: Clone>(
    tree: &Octree<T>,
    center: Vec3,
    radius: f32,
) -> SmallVec<[&T; 8]> {
    let mut buf: Vec<&T> = Vec::new();
    collect_sphere(tree, center, radius, &mut buf);
    SmallVec::from_vec(buf)
}

pub(super) fn collect_frustum_smallvec<'a, T: Clone>(
    tree: &'a Octree<T>,
    frustum: &Frustum,
) -> SmallVec<[&'a T; 8]> {
    let mut buf: Vec<&T> = Vec::new();
    collect_frustum(tree, frustum, &mut buf);
    SmallVec::from_vec(buf)
}
