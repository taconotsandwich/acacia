use glam::Vec3;

use super::TileCoord;

/// Flat tile-level BVH. Each leaf carries the coord of one loaded tile. The
/// build is bottom-up via median split on the XZ centroid axis; on small
/// loaded counts (< ~64 tiles) this is dominated by the constant overhead so
/// rebuilding on every load is cheap.
#[derive(Clone, Debug, Default)]
pub(super) struct TileBvh {
    nodes: Vec<TileBvhNode>,
    /// Stable coord lookup: leaf payloads are indices into this vector.
    coords: Vec<TileCoord>,
}

#[derive(Clone, Debug)]
struct TileBvhNode {
    aabb_min: Vec3,
    aabb_max: Vec3,
    /// Non-negative values are escape indices for internal nodes; negative
    /// values encode leaf indices as `-(coord_index + 1)`.
    child_or_leaf: i32,
}

impl Default for TileBvhNode {
    fn default() -> Self {
        Self {
            aabb_min: Vec3::ZERO,
            aabb_max: Vec3::ZERO,
            child_or_leaf: 0,
        }
    }
}

impl TileBvh {
    pub(super) fn build(entries: Vec<(TileCoord, Vec3, Vec3)>) -> Self {
        let mut coords: Vec<TileCoord> = Vec::with_capacity(entries.len());
        let mut prims: Vec<TilePrim> = Vec::with_capacity(entries.len());
        for (idx, (coord, min, max)) in entries.into_iter().enumerate() {
            coords.push(coord);
            let centroid = (min + max) * 0.5;
            prims.push(TilePrim {
                index: idx as u32,
                aabb_min: min,
                aabb_max: max,
                centroid,
            });
        }
        if prims.is_empty() {
            return Self {
                nodes: Vec::new(),
                coords,
            };
        }
        let mut nodes: Vec<TileBvhNode> = Vec::with_capacity(prims.len() * 2);
        build_tile_recursive(&mut prims, &mut nodes);
        Self { nodes, coords }
    }

    pub(super) fn query_aabb(&self, aabb_min: Vec3, aabb_max: Vec3) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        if self.nodes.is_empty() {
            return out;
        }
        let mut i = 0_usize;
        while i < self.nodes.len() {
            let node = &self.nodes[i];
            if aabb_overlap(node.aabb_min, node.aabb_max, aabb_min, aabb_max) {
                if node.child_or_leaf < 0 {
                    let idx = (-(node.child_or_leaf + 1)) as u32;
                    out.push(idx);
                    i += 1;
                } else {
                    i += 1;
                }
            } else if node.child_or_leaf < 0 {
                i += 1;
            } else {
                i = node.child_or_leaf as usize;
            }
        }
        out
    }

    pub(super) fn coord_of(&self, leaf_index: u32) -> Option<TileCoord> {
        self.coords.get(leaf_index as usize).copied()
    }
}

struct TilePrim {
    index: u32,
    aabb_min: Vec3,
    aabb_max: Vec3,
    centroid: Vec3,
}

fn build_tile_recursive(prims: &mut [TilePrim], nodes: &mut Vec<TileBvhNode>) {
    let node_index = nodes.len();
    nodes.push(TileBvhNode::default());

    let (pmin, pmax) = aabb_of_tile_prims(prims);
    nodes[node_index].aabb_min = pmin;
    nodes[node_index].aabb_max = pmax;

    if prims.len() == 1 {
        let idx = prims[0].index as i32;
        nodes[node_index].child_or_leaf = -(idx + 1);
        return;
    }

    let (cmin, cmax) = centroid_range_tile(prims);
    let extents = cmax - cmin;
    let axis = if extents.x >= extents.z { 0 } else { 2 };

    prims.sort_by(|a, b| {
        let av = if axis == 0 {
            a.centroid.x
        } else {
            a.centroid.z
        };
        let bv = if axis == 0 {
            b.centroid.x
        } else {
            b.centroid.z
        };
        av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mid = (prims.len() / 2).max(1).min(prims.len() - 1);
    let (left_slice, right_slice) = prims.split_at_mut(mid);
    build_tile_recursive(left_slice, nodes);
    build_tile_recursive(right_slice, nodes);
    nodes[node_index].child_or_leaf = nodes.len() as i32;
}

fn aabb_of_tile_prims(prims: &[TilePrim]) -> (Vec3, Vec3) {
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

fn centroid_range_tile(prims: &[TilePrim]) -> (Vec3, Vec3) {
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

fn aabb_overlap(a_min: Vec3, a_max: Vec3, b_min: Vec3, b_max: Vec3) -> bool {
    a_min.x <= b_max.x
        && a_max.x >= b_min.x
        && a_min.y <= b_max.y
        && a_max.y >= b_min.y
        && a_min.z <= b_max.z
        && a_max.z >= b_min.z
}
