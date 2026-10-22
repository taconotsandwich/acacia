//! A bounding volume hierarchy over the scene's triangles, built with the
//! binned surface area heuristic and stored flat in depth-first order.

use glam::Vec3;

use crate::backend::{Hit, Ray};
use crate::scene::Triangle;

/// Triangles a leaf holds at most.
const LEAF_SIZE: usize = 4;
/// Candidate split planes per node.
const BINS: usize = 12;
/// Below this depth nodes split at the median instead, which bounds the tree
/// depth by `SAH_DEPTH + log2(triangles)` and so the traversal stack.
const SAH_DEPTH: u32 = 48;
const STACK_SIZE: usize = 128;

/// A node: a leaf when `count > 0` (triangles `index..index + count`),
/// otherwise an interior node whose children are the next node and `index`.
#[derive(Debug, Clone, Copy)]
struct Node {
    min: Vec3,
    max: Vec3,
    index: u32,
    count: u32,
}

/// A triangle ready for Möller-Trumbore tests.
#[derive(Debug, Clone, Copy)]
struct Prepared {
    v0: Vec3,
    edge1: Vec3,
    edge2: Vec3,
    /// The triangle's index in the scene.
    index: u32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Bvh {
    nodes: Vec<Node>,
    triangles: Vec<Prepared>,
}

#[derive(Debug, Clone, Copy)]
struct Item {
    min: Vec3,
    max: Vec3,
    centroid: Vec3,
    triangle: u32,
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    const EMPTY: Self = Self {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
    };

    fn grow(&mut self, min: Vec3, max: Vec3) {
        self.min = self.min.min(min);
        self.max = self.max.max(max);
    }

    fn half_area(&self) -> f32 {
        let size = (self.max - self.min).max(Vec3::ZERO);
        size.x * size.y + size.y * size.z + size.z * size.x
    }
}

impl Bvh {
    pub(crate) fn build(triangles: &[Triangle]) -> Self {
        let mut items: Vec<Item> = triangles
            .iter()
            .enumerate()
            .map(|(index, triangle)| {
                let [a, b, c] = triangle.vertices;
                let min = a.min(b).min(c);
                let max = a.max(b).max(c);
                Item {
                    min,
                    max,
                    centroid: (min + max) * 0.5,
                    triangle: index as u32,
                }
            })
            .collect();
        let mut nodes = Vec::with_capacity(items.len().max(1) * 2);
        if !items.is_empty() {
            build_node(&mut nodes, &mut items, 0, 0);
        }
        let triangles = items
            .iter()
            .map(|item| {
                let [a, b, c] = triangles[item.triangle as usize].vertices;
                Prepared {
                    v0: a,
                    edge1: b - a,
                    edge2: c - a,
                    index: item.triangle,
                }
            })
            .collect();
        Self { nodes, triangles }
    }

    pub(crate) fn closest_hit(&self, ray: &Ray) -> Option<Hit> {
        let inverse = ray.direction.recip();
        let mut t_max = ray.t_max;
        let mut best = None;
        let mut stack = [(0u32, 0.0f32); STACK_SIZE];
        let mut depth = 0;
        let mut node = 0;
        if !self.reaches_root(ray, inverse) {
            return None;
        }
        loop {
            let current = self.nodes[node];
            if current.count > 0 {
                for triangle in self.leaf(&current) {
                    if let Some((t, u, v)) = triangle.intersect(ray, t_max) {
                        t_max = t;
                        best = Some(Hit {
                            t,
                            triangle: triangle.index,
                            u,
                            v,
                        });
                    }
                }
            } else {
                let left = node + 1;
                let right = current.index as usize;
                let left_t = slab(&self.nodes[left], ray.origin, inverse, t_max);
                let right_t = slab(&self.nodes[right], ray.origin, inverse, t_max);
                match (left_t, right_t) {
                    (Some(a), Some(b)) => {
                        let (near, far, far_t) = if a <= b {
                            (left, right, b)
                        } else {
                            (right, left, a)
                        };
                        stack[depth] = (far as u32, far_t);
                        depth += 1;
                        node = near;
                        continue;
                    }
                    (Some(_), None) => {
                        node = left;
                        continue;
                    }
                    (None, Some(_)) => {
                        node = right;
                        continue;
                    }
                    (None, None) => {}
                }
            }
            // Pop the next node the ray still reaches before its best hit.
            loop {
                if depth == 0 {
                    return best;
                }
                depth -= 1;
                let (next, entry) = stack[depth];
                if entry < t_max {
                    node = next as usize;
                    break;
                }
            }
        }
    }

    pub(crate) fn occluded(&self, ray: &Ray) -> bool {
        let inverse = ray.direction.recip();
        let mut stack = [0u32; STACK_SIZE];
        let mut depth = 1;
        if !self.reaches_root(ray, inverse) {
            return false;
        }
        while depth > 0 {
            depth -= 1;
            let node = stack[depth] as usize;
            let current = self.nodes[node];
            if current.count > 0 {
                if self
                    .leaf(&current)
                    .iter()
                    .any(|triangle| triangle.intersect(ray, ray.t_max).is_some())
                {
                    return true;
                }
                continue;
            }
            for child in [node + 1, current.index as usize] {
                if slab(&self.nodes[child], ray.origin, inverse, ray.t_max).is_some() {
                    stack[depth] = child as u32;
                    depth += 1;
                }
            }
        }
        false
    }

    fn reaches_root(&self, ray: &Ray, inverse: Vec3) -> bool {
        self.nodes
            .first()
            .is_some_and(|root| slab(root, ray.origin, inverse, ray.t_max).is_some())
    }

    fn leaf(&self, node: &Node) -> &[Prepared] {
        let first = node.index as usize;
        &self.triangles[first..first + node.count as usize]
    }
}

impl Prepared {
    /// Möller-Trumbore, from both sides: `(t, u, v)` for a hit in `(0, t_max)`.
    fn intersect(&self, ray: &Ray, t_max: f32) -> Option<(f32, f32, f32)> {
        let p = ray.direction.cross(self.edge2);
        let determinant = self.edge1.dot(p);
        if determinant.abs() < 1e-12 {
            return None;
        }
        let inverse = 1.0 / determinant;
        let s = ray.origin - self.v0;
        let u = s.dot(p) * inverse;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = s.cross(self.edge1);
        let v = ray.direction.dot(q) * inverse;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = self.edge2.dot(q) * inverse;
        (t > 0.0 && t < t_max).then_some((t, u, v))
    }
}

/// The distance at which the ray enters the node's box, if it does before
/// `t_max`.
fn slab(node: &Node, origin: Vec3, inverse: Vec3, t_max: f32) -> Option<f32> {
    let t0 = (node.min - origin) * inverse;
    let t1 = (node.max - origin) * inverse;
    let near = t0.min(t1).max_element().max(0.0);
    let far = t0.max(t1).min_element().min(t_max);
    (near <= far).then_some(near)
}

fn build_node(nodes: &mut Vec<Node>, items: &mut [Item], first: usize, depth: u32) {
    let mut bounds = Bounds::EMPTY;
    for item in items.iter() {
        bounds.grow(item.min, item.max);
    }
    let index = nodes.len();
    nodes.push(Node {
        min: bounds.min,
        max: bounds.max,
        index: first as u32,
        count: items.len() as u32,
    });
    if items.len() <= LEAF_SIZE {
        return;
    }
    let middle = split(items, depth);
    let (left, right) = items.split_at_mut(middle);
    nodes[index].count = 0;
    build_node(nodes, left, first, depth + 1);
    nodes[index].index = nodes.len() as u32;
    build_node(nodes, right, first + middle, depth + 1);
}

/// Reorder `items` into two non-empty halves and return where the second
/// starts.
fn split(items: &mut [Item], depth: u32) -> usize {
    let mut centroids = Bounds::EMPTY;
    for item in items.iter() {
        centroids.grow(item.centroid, item.centroid);
    }
    let extent = centroids.max - centroids.min;
    let axis = if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    };
    if depth < SAH_DEPTH && extent[axis] > 0.0 {
        if let Some(middle) = sah_split(items, axis, centroids.min[axis], extent[axis]) {
            return middle;
        }
    }
    let middle = items.len() / 2;
    items.select_nth_unstable_by(middle, |a, b| a.centroid[axis].total_cmp(&b.centroid[axis]));
    middle
}

fn sah_split(items: &mut [Item], axis: usize, origin: f32, extent: f32) -> Option<usize> {
    let scale = BINS as f32 / extent;
    let bin_of = |item: &Item| (((item.centroid[axis] - origin) * scale) as usize).min(BINS - 1);
    let mut bins = [(Bounds::EMPTY, 0usize); BINS];
    for item in items.iter() {
        let bin = &mut bins[bin_of(item)];
        bin.0.grow(item.min, item.max);
        bin.1 += 1;
    }
    // Cost of splitting after bin `i`: the left part's area times its count
    // plus the right part's.
    let mut left_cost = [0.0f32; BINS];
    let mut left_count = [0usize; BINS];
    let mut grown = Bounds::EMPTY;
    let mut count = 0;
    for (i, (bounds, bin_count)) in bins.iter().enumerate() {
        if *bin_count > 0 {
            grown.grow(bounds.min, bounds.max);
        }
        count += bin_count;
        left_count[i] = count;
        left_cost[i] = grown.half_area() * count as f32;
    }
    let mut best: Option<(usize, f32)> = None;
    let mut grown = Bounds::EMPTY;
    let mut count = 0;
    for i in (1..BINS).rev() {
        let (bounds, bin_count) = bins[i];
        if bin_count > 0 {
            grown.grow(bounds.min, bounds.max);
        }
        count += bin_count;
        if count == 0 || left_count[i - 1] == 0 {
            continue;
        }
        let cost = left_cost[i - 1] + grown.half_area() * count as f32;
        if best.is_none_or(|(_, best_cost)| cost < best_cost) {
            best = Some((i - 1, cost));
        }
    }
    let (last_left_bin, _) = best?;
    let mut middle = 0;
    for i in 0..items.len() {
        if bin_of(&items[i]) <= last_left_bin {
            items.swap(i, middle);
            middle += 1;
        }
    }
    Some(middle)
}

#[cfg(test)]
#[path = "tests/bvh/mod.rs"]
mod tests;
