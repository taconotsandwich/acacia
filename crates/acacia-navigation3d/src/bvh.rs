//! Bounding volume hierarchy used to accelerate navmesh spatial queries
//! (`SamplePosition`, `FindNearestPoly`). The tree is stored in a flat array
//! in DFS pre-order with a "skip index" encoding:
//!
//! * Internal node: `child_or_leaf >= 0` is the index of the next node to
//!   visit after skipping this subtree (the "escape index"). On AABB hit,
//!   traversal advances to `i + 1`; on miss, traversal jumps to
//!   `child_or_leaf`.
//! * Leaf node: `child_or_leaf < 0` encodes a polygon index as
//!   `-(poly_index + 1)`.
//!
//! Construction is bottom-up via median split on the longest centroid axis.
//! Each leaf holds a single polygon index. The flat-array layout makes
//! traversal allocation-free and serialization-stable: the on-disk format
//! stores a single `i32` per node.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::nav_mesh::NavMeshPolygon3D;

/// A single node in the BVH. See module docs for the `child_or_leaf`
/// encoding.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavBvhNode {
    /// Axis-aligned bounding box minimum.
    pub aabb_min: Vec3,
    /// Axis-aligned bounding box maximum.
    pub aabb_max: Vec3,
    /// Escape index for internal nodes (`>= 0`) or encoded polygon leaf
    /// (`< 0`, value = `-(poly_index + 1)`).
    pub child_or_leaf: i32,
}

impl NavBvhNode {
    /// True when this node is a leaf (holds a polygon index, not an escape
    /// index).
    pub fn is_leaf(&self) -> bool {
        self.child_or_leaf < 0
    }

    /// Decode the polygon index from a leaf node. Returns `None` when the node
    /// is not a leaf.
    pub fn polygon_index(&self) -> Option<u32> {
        if self.is_leaf() {
            Some((-(self.child_or_leaf + 1)) as u32)
        } else {
            None
        }
    }

    /// Escape index for an internal node (the next node to visit after
    /// skipping this subtree). Returns `None` when the node is a leaf.
    pub fn escape_index(&self) -> Option<usize> {
        if self.is_leaf() {
            None
        } else {
            Some(self.child_or_leaf as usize)
        }
    }
}

/// Bounding volume hierarchy over the navmesh polygons. Used for O(log n)
/// spatial lookups during `sample_position` and `find_nearest_poly`.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavBvh {
    /// Flat array of BVH nodes in DFS pre-order. Index 0 is the root.
    pub nodes: Vec<NavBvhNode>,
}

impl NavBvh {
    /// Construct an empty BVH.
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Build a BVH over the supplied polygons, bottom-up via median split on
    /// the longest axis of the centroid range. Each leaf holds a single
    /// polygon index.
    pub fn build(polygons: &[NavMeshPolygon3D], vertices: &[Vec3]) -> Self {
        if polygons.is_empty() {
            return Self::new();
        }

        // Compute per-polygon AABBs and centroids.
        let prim_count = polygons.len();
        let mut prims: Vec<Primitive> = Vec::with_capacity(prim_count);
        for (idx, poly) in polygons.iter().enumerate() {
            let (pmin, pmax) = polygon_aabb(poly, vertices);
            let centroid = (pmin + pmax) * 0.5;
            prims.push(Primitive {
                index: idx as u32,
                aabb_min: pmin,
                aabb_max: pmax,
                centroid,
            });
        }

        let mut nodes: Vec<NavBvhNode> = Vec::with_capacity(prim_count * 2);
        build_recursive(&mut prims, &mut nodes);
        Self { nodes }
    }

    /// Return polygon indices whose AABB overlaps the query AABB. Returns an
    /// empty vector for an empty BVH.
    pub fn query_aabb(&self, aabb_min: Vec3, aabb_max: Vec3) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        if self.nodes.is_empty() {
            return out;
        }
        let mut i = 0_usize;
        while i < self.nodes.len() {
            let node = &self.nodes[i];
            if aabb_overlap(node.aabb_min, node.aabb_max, aabb_min, aabb_max) {
                if let Some(poly_index) = node.polygon_index() {
                    out.push(poly_index);
                    i += 1;
                } else {
                    // Hit on an internal node: descend.
                    i += 1;
                }
            } else {
                // Miss: skip the subtree.
                match node.escape_index() {
                    Some(escape) => i = escape,
                    None => i += 1,
                }
            }
        }
        out
    }

    /// Return polygon indices whose AABB overlaps a sphere of `radius` centered
    /// at `p`. Implemented as an AABB query against the bounding box of the
    /// sphere.
    pub fn query_point(&self, p: Vec3, radius: f32) -> Vec<u32> {
        let r = radius.max(0.0);
        let extents = Vec3::splat(r);
        self.query_aabb(p - extents, p + extents)
    }
}

/// Internal helper holding per-polygon AABB and centroid during the build.
struct Primitive {
    index: u32,
    aabb_min: Vec3,
    aabb_max: Vec3,
    centroid: Vec3,
}

fn polygon_aabb(poly: &NavMeshPolygon3D, vertices: &[Vec3]) -> (Vec3, Vec3) {
    let mut pmin = Vec3::splat(f32::INFINITY);
    let mut pmax = Vec3::splat(f32::NEG_INFINITY);
    let count = poly.vertex_count.min(6) as usize;
    let mut any = false;
    for &vi in poly.vertex_indices.iter().take(count) {
        if vi == NavMeshPolygon3D::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            pmin = pmin.min(*v);
            pmax = pmax.max(*v);
            any = true;
        }
    }
    if !any {
        // Degenerate polygon: return a zero-volume AABB at the origin so we
        // still emit a leaf, but it will not overlap any real query.
        (Vec3::ZERO, Vec3::ZERO)
    } else {
        (pmin, pmax)
    }
}

fn build_recursive(prims: &mut [Primitive], nodes: &mut Vec<NavBvhNode>) {
    // Reserve this node's slot and remember its index so we can update its
    // escape index after recursing.
    let node_index = nodes.len();
    nodes.push(NavBvhNode {
        aabb_min: Vec3::ZERO,
        aabb_max: Vec3::ZERO,
        child_or_leaf: 0,
    });

    // Compute bounding box of the primitive set.
    let (pmin, pmax) = aabb_of_prims(prims);
    nodes[node_index].aabb_min = pmin;
    nodes[node_index].aabb_max = pmax;

    if prims.len() == 1 {
        // Leaf: encode polygon index as -(index + 1) so we can also represent 0.
        let poly_index = prims[0].index as i32;
        nodes[node_index].child_or_leaf = -(poly_index + 1);
        return;
    }

    // Choose the longest axis of the centroid range as the split axis.
    let (cmin, cmax) = centroid_range(prims);
    let extents = cmax - cmin;
    let axis = longest_axis(extents);

    // Stable sort by centroid along that axis, then split at the median.
    prims.sort_by(|a, b| {
        let av = axis_value(a.centroid, axis);
        let bv = axis_value(b.centroid, axis);
        av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mid = prims.len() / 2;
    // Guard against the degenerate case where all centroids are identical:
    // ensure mid >= 1 so neither subset is empty.
    let mid = mid.max(1).min(prims.len() - 1);
    let (left_slice, right_slice) = prims.split_at_mut(mid);

    // Recurse depth-first into left, then right. After building both
    // subtrees, the escape index for this internal node is the current
    // `nodes.len()` (the node that follows the entire subtree).
    build_recursive(left_slice, nodes);
    build_recursive(right_slice, nodes);

    nodes[node_index].child_or_leaf = nodes.len() as i32;
}

fn aabb_of_prims(prims: &[Primitive]) -> (Vec3, Vec3) {
    let mut pmin = Vec3::splat(f32::INFINITY);
    let mut pmax = Vec3::splat(f32::NEG_INFINITY);
    for p in prims {
        pmin = pmin.min(p.aabb_min);
        pmax = pmax.max(p.aabb_max);
    }
    if !pmin.is_finite() || !pmax.is_finite() {
        (Vec3::ZERO, Vec3::ZERO)
    } else {
        (pmin, pmax)
    }
}

fn centroid_range(prims: &[Primitive]) -> (Vec3, Vec3) {
    let mut cmin = Vec3::splat(f32::INFINITY);
    let mut cmax = Vec3::splat(f32::NEG_INFINITY);
    for p in prims {
        cmin = cmin.min(p.centroid);
        cmax = cmax.max(p.centroid);
    }
    if !cmin.is_finite() || !cmax.is_finite() {
        (Vec3::ZERO, Vec3::ZERO)
    } else {
        (cmin, cmax)
    }
}

fn longest_axis(extents: Vec3) -> u8 {
    if extents.x >= extents.y && extents.x >= extents.z {
        0
    } else if extents.y >= extents.z {
        1
    } else {
        2
    }
}

fn axis_value(v: Vec3, axis: u8) -> f32 {
    match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

fn aabb_overlap(a_min: Vec3, a_max: Vec3, b_min: Vec3, b_max: Vec3) -> bool {
    a_min.x <= b_max.x
        && a_max.x >= b_min.x
        && a_min.y <= b_max.y
        && a_max.y >= b_min.y
        && a_min.z <= b_max.z
        && a_max.z >= b_min.z
}

#[cfg(test)]
#[path = "tests/bvh/mod.rs"]
mod tests;
