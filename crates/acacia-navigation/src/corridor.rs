//! A* over a polygon adjacency graph, for any dimension. The caller names
//! the graph through two closures: one lists a polygon's passable
//! neighbours with the cost of stepping into each, the other estimates the
//! remaining cost to the goal. The search never sees positions or areas.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use hashbrown::HashMap;

/// An ordered corridor of polygon indices produced by [`find_corridor`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Corridor {
    /// Polygon indices in traversal order.
    pub polygons: Vec<u32>,
    /// Total graph cost along the corridor.
    pub cost: f32,
}

/// Find the cheapest corridor from `start` to `goal`.
///
/// `neighbours(polygon, out)` appends each polygon reachable from `polygon`
/// with the non-negative cost of stepping into it; impassable polygons are
/// left out. `heuristic(polygon)` estimates the cost from `polygon` to the
/// goal and must not overestimate it for the corridor to be the cheapest.
/// Polygon indices from `max_nodes` up are ignored.
///
/// Returns `None` when the goal cannot be reached, and a one-polygon
/// corridor of cost `0.0` when `start == goal`.
pub fn find_corridor(
    start: u32,
    goal: u32,
    max_nodes: usize,
    mut neighbours: impl FnMut(u32, &mut Vec<(u32, f32)>),
    heuristic: impl Fn(u32) -> f32,
) -> Option<Corridor> {
    if start as usize >= max_nodes || goal as usize >= max_nodes {
        return None;
    }
    if start == goal {
        return Some(Corridor {
            polygons: vec![start],
            cost: 0.0,
        });
    }

    let mut g_score: HashMap<u32, f32> = HashMap::new();
    let mut came_from: HashMap<u32, u32> = HashMap::new();
    let mut open: BinaryHeap<OpenNode> = BinaryHeap::new();
    let mut edges: Vec<(u32, f32)> = Vec::new();

    g_score.insert(start, 0.0);
    open.push(OpenNode {
        f: heuristic(start),
        g: 0.0,
        polygon: start,
    });

    while let Some(current) = open.pop() {
        // The open set keeps duplicate entries when a polygon is re-scored
        // with a lower g; skip any whose g is no longer the best.
        if let Some(&best_g) = g_score.get(&current.polygon)
            && current.g > best_g
        {
            continue;
        }
        if current.polygon == goal {
            return Some(reconstruct(&came_from, goal, current.g));
        }

        edges.clear();
        neighbours(current.polygon, &mut edges);
        for &(neighbour, cost) in &edges {
            if neighbour as usize >= max_nodes {
                continue;
            }
            let tentative = current.g + cost;
            let better = match g_score.get(&neighbour) {
                Some(&existing) => tentative < existing,
                None => true,
            };
            if better {
                g_score.insert(neighbour, tentative);
                came_from.insert(neighbour, current.polygon);
                open.push(OpenNode {
                    f: tentative + heuristic(neighbour),
                    g: tentative,
                    polygon: neighbour,
                });
            }
        }
    }

    None
}

fn reconstruct(came_from: &HashMap<u32, u32>, goal: u32, cost: f32) -> Corridor {
    let mut polygons = vec![goal];
    let mut current = goal;
    while let Some(&previous) = came_from.get(&current) {
        polygons.push(previous);
        current = previous;
    }
    polygons.reverse();
    Corridor { polygons, cost }
}

/// Open-set entry, ordered by `f` ascending in the max-heap. `g` is the
/// accumulated cost used to recognise stale entries.
#[derive(Clone, Copy, Debug)]
struct OpenNode {
    f: f32,
    g: f32,
    polygon: u32,
}

impl PartialEq for OpenNode {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f && self.polygon == other.polygon
    }
}

impl Eq for OpenNode {}

impl Ord for OpenNode {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap; invert so the smaller f wins. NaN compares
        // equal and falls back to the polygon index.
        other
            .f
            .partial_cmp(&self.f)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.polygon.cmp(&self.polygon))
    }
}

impl PartialOrd for OpenNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
#[path = "tests/corridor/mod.rs"]
mod tests;
