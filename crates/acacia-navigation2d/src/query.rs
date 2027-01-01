//! Paths, position samples, raycasts and reachability over a shared
//! [`NavMesh2D`]. Paths run the base A* over the polygon graph, then the base
//! funnel through the shared edges.

use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::{MAX_AREAS, NavAreaId};
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::corridor::find_corridor;
use acacia_navigation::engine::{nav_path_from_waypoints, stored_area};
use acacia_navigation::funnel::{FunnelCorner, funnel_walk};
use acacia_navigation::raycast::NavRaycastReason;
use glam::Vec2;

use crate::NavPath2D;
use crate::nav_mesh::{NavMesh2D, NavMeshPolygon2D};

/// How far from the navmesh a query's end points are moved onto it, the
/// horizontal reach of the 3D query.
const SNAP_DISTANCE: f32 = 2.0;

/// The point of a navmesh found by [`NavMeshQuery2D::sample_position`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct NavMeshHit2D {
    /// The point on the navmesh.
    pub position: Vector2,
    /// From the navmesh toward the sampled point, or zero when the point was
    /// on the navmesh.
    pub normal: Vector2,
    /// Distance from the sampled point.
    pub distance: f32,
    /// The polygon holding [`Self::position`].
    pub polygon_index: u32,
    /// That polygon's area index.
    pub area: NavAreaId,
}

/// Where a navmesh raycast stopped before its end point, and why.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct NavRaycastHit2D {
    /// The farthest point the ray reached, or its start when it never got on
    /// the navmesh.
    pub point: Vector2,
    /// Out of the navmesh across the edge the ray stopped at, or zero when it
    /// stopped at none.
    pub normal: Vector2,
    /// Distance from the ray's start to [`Self::point`].
    pub distance: f32,
    /// Why the ray stopped.
    pub reason: NavRaycastReason,
}

impl NavRaycastHit2D {
    /// A ray from `start` that never got on a navmesh, for `reason`.
    pub(crate) fn at_start(start: Vector2, reason: NavRaycastReason) -> Self {
        Self {
            point: start,
            normal: Vector2::ZERO,
            distance: 0.0,
            reason,
        }
    }
}

/// Queries over a shared [`NavMesh2D`] with one area cost table. Clones share
/// the navmesh, so a query can be handed to another thread.
#[derive(Clone, Debug)]
pub struct NavMeshQuery2D {
    nav_mesh: Arc<NavMesh2D>,
    area_costs: [f32; MAX_AREAS],
}

impl NavMeshQuery2D {
    /// A query over `nav_mesh` with the built-in area costs.
    pub fn new(nav_mesh: Arc<NavMesh2D>) -> Self {
        Self {
            nav_mesh,
            area_costs: *acacia_navigation::engine::area_costs_for_agent(
                &NavAreaCosts::default(),
                NavAgentTypeId::new(0),
            ),
        }
    }

    /// The navmesh this query reads.
    pub fn nav_mesh(&self) -> &Arc<NavMesh2D> {
        &self.nav_mesh
    }

    /// Set the cost multiplier of `area`; `0.0` makes it impassable. Indices
    /// from [`MAX_AREAS`] up are ignored.
    pub fn set_area_cost(&mut self, area: u8, cost: f32) {
        if let Some(slot) = self.area_costs.get_mut(usize::from(area)) {
            *slot = cost;
        }
    }

    /// The cost multiplier of `area`, or `0.0` for an index from
    /// [`MAX_AREAS`] up.
    pub fn area_cost(&self, area: u8) -> f32 {
        self.area_costs.get(usize::from(area)).copied().unwrap_or(0.0)
    }

    /// The cheapest path from `start` to `goal`, both moved onto the navmesh
    /// first. Empty when either is off the navmesh or the goal cannot be
    /// reached.
    pub fn find_path(&self, start: Vec2, goal: Vec2) -> NavPath2D {
        let nav_mesh = &*self.nav_mesh;
        let (Some((start_polygon, start)), Some((goal_polygon, goal))) = (
            nav_mesh.closest_point(start, SNAP_DISTANCE),
            nav_mesh.closest_point(goal, SNAP_DISTANCE),
        ) else {
            return NavPath2D::empty();
        };
        let corridor = if start_polygon == goal_polygon {
            vec![start_polygon]
        } else {
            if !self.polygon_passable(start_polygon) || !self.polygon_passable(goal_polygon) {
                return NavPath2D::empty();
            }
            match self.corridor(start_polygon, start, goal_polygon, goal) {
                Some(corridor) => corridor,
                None => return NavPath2D::empty(),
            }
        };

        let portals: Vec<[Vec2; 2]> = corridor
            .windows(2)
            .map(|pair| {
                let polygon = &nav_mesh.polygons()[pair[0] as usize];
                let edge = polygon
                    .neighbors
                    .iter()
                    .position(|&neighbor| neighbor == pair[1])
                    .expect("corridor polygons share an edge");
                let count = polygon.vertex_indices.len();
                let vertex = |i: usize| nav_mesh.vertices()[polygon.vertex_indices[i] as usize];
                // The polygon lies left of its counter-clockwise edge, so
                // leaving through it the edge's end is on the left.
                [vertex((edge + 1) % count), vertex(edge)]
            })
            .collect();
        let mut corners: Vec<FunnelCorner> = Vec::new();
        funnel_walk(start, goal, &portals, &mut corners);
        let mut waypoints: Vec<Vec2> = corners.iter().map(|corner| corner.position).collect();
        waypoints.dedup_by(|b, a| a.distance_squared(*b) < 1e-10);
        nav_path_from_waypoints(waypoints.to_script(), goal.to_script())
    }

    /// The point of the navmesh closest to `pos`, within `max_distance`.
    pub fn sample_position(&self, pos: Vec2, max_distance: f32) -> Option<NavMeshHit2D> {
        let (polygon, position) = self.nav_mesh.closest_point(pos, max_distance)?;
        Some(NavMeshHit2D {
            position: position.to_script(),
            normal: (pos - position).normalize_or_zero().to_script(),
            distance: pos.distance(position),
            polygon_index: polygon,
            area: stored_area(self.nav_mesh.polygons()[polygon as usize].area),
        })
    }

    /// Walk the straight line from `start` (moved onto the navmesh) toward
    /// `end` and stop at the first wall. `None` means the whole line is
    /// walkable. Area costs do not stop the ray.
    pub fn raycast(&self, start: Vec2, end: Vec2) -> Option<NavRaycastHit2D> {
        let nav_mesh = &*self.nav_mesh;
        let Some((mut polygon, mut position)) = nav_mesh.closest_point(start, SNAP_DISTANCE) else {
            return Some(NavRaycastHit2D::at_start(
                start.to_script(),
                NavRaycastReason::StartOffMesh,
            ));
        };
        let stop = |at: Vec2, normal: Vec2| {
            Some(NavRaycastHit2D {
                point: at.to_script(),
                normal: normal.to_script(),
                distance: start.distance(at),
                reason: NavRaycastReason::Edge,
            })
        };
        for _ in 0..=nav_mesh.polygons().len() {
            if nav_mesh.contains(polygon, end) {
                return None;
            }
            let direction = end - position;
            // The ray leaves a convex polygon through the edge it crosses
            // first among those it heads out of.
            let exit = nav_mesh
                .edges(polygon)
                .enumerate()
                .filter_map(|(edge, (a, b))| {
                    let normal = Vec2::new(b.y - a.y, a.x - b.x).normalize();
                    let speed = direction.dot(normal);
                    (speed > 0.0).then(|| (edge, normal, (a - position).dot(normal) / speed))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            let Some((edge, normal, t)) = exit else {
                return stop(position, Vec2::ZERO);
            };
            position += direction * t.clamp(0.0, 1.0);
            let neighbor = nav_mesh.polygons()[polygon as usize].neighbors[edge];
            if neighbor == NavMeshPolygon2D::SENTINEL {
                return stop(position, normal);
            }
            polygon = neighbor;
        }
        stop(position, Vec2::ZERO)
    }

    /// The point nearest to `position`, within reach of a path's end points, on
    /// a polygon whose area is not blocked.
    pub(crate) fn nearest_walkable(&self, position: Vec2) -> Option<Vec2> {
        self.nav_mesh
            .closest_point_where(position, SNAP_DISTANCE, |polygon| self.polygon_passable(polygon))
            .map(|(_, point)| point)
    }

    /// Whether [`Self::find_path`] from `start` to `goal` finds a path.
    pub fn is_reachable(&self, start: Vec2, goal: Vec2) -> bool {
        let nav_mesh = &*self.nav_mesh;
        let (Some((start_polygon, _)), Some((goal_polygon, _))) = (
            nav_mesh.closest_point(start, SNAP_DISTANCE),
            nav_mesh.closest_point(goal, SNAP_DISTANCE),
        ) else {
            return false;
        };
        if start_polygon == goal_polygon {
            return true;
        }
        if !self.polygon_passable(start_polygon)
            || !self.polygon_passable(goal_polygon)
            || nav_mesh.component_of(start_polygon) != nav_mesh.component_of(goal_polygon)
        {
            return false;
        }
        if self.present_area_costs().all(|cost| cost > 0.0) {
            return true;
        }
        let polygons = nav_mesh.polygons();
        let mut visited = vec![false; polygons.len()];
        let mut stack = vec![start_polygon];
        visited[start_polygon as usize] = true;
        while let Some(polygon) = stack.pop() {
            if polygon == goal_polygon {
                return true;
            }
            for &neighbor in &polygons[polygon as usize].neighbors {
                if neighbor != NavMeshPolygon2D::SENTINEL
                    && !visited[neighbor as usize]
                    && self.polygon_passable(neighbor)
                {
                    visited[neighbor as usize] = true;
                    stack.push(neighbor);
                }
            }
        }
        false
    }

    /// Replace the whole area cost table.
    pub(crate) fn set_area_costs(&mut self, costs: &[f32; MAX_AREAS]) {
        self.area_costs = *costs;
    }

    fn polygon_passable(&self, polygon: u32) -> bool {
        self.area_cost(self.nav_mesh.polygons()[polygon as usize].area) > 0.0
    }

    /// The cost of each area some polygon has.
    fn present_area_costs(&self) -> impl Iterator<Item = f32> + '_ {
        let areas = self.nav_mesh.areas();
        (0..MAX_AREAS)
            .filter(move |&area| areas & (1_u64 << area) != 0)
            .map(move |area| self.area_costs[area])
    }

    /// The polygons from `start_polygon` to `goal_polygon` in order. Steps
    /// cost the distance between polygon centroids times the area cost of the
    /// polygon stepped into; the end polygons stand at the query points.
    fn corridor(&self, start_polygon: u32, start: Vec2, goal_polygon: u32, goal: Vec2) -> Option<Vec<u32>> {
        let nav_mesh = &*self.nav_mesh;
        let point = |polygon: u32| {
            if polygon == start_polygon {
                start
            } else if polygon == goal_polygon {
                goal
            } else {
                nav_mesh.centroid(polygon)
            }
        };
        // The cheapest area present bounds every step's cost per unit, so the
        // scaled straight line never overestimates.
        let scale = self
            .present_area_costs()
            .filter(|&cost| cost > 0.0)
            .fold(1.0_f32, f32::min);
        let neighbours = |polygon: u32, out: &mut Vec<(u32, f32)>| {
            let from = point(polygon);
            for &neighbor in &nav_mesh.polygons()[polygon as usize].neighbors {
                if neighbor == NavMeshPolygon2D::SENTINEL || !self.polygon_passable(neighbor) {
                    continue;
                }
                let cost = self.area_cost(nav_mesh.polygons()[neighbor as usize].area);
                out.push((neighbor, from.distance(point(neighbor)) * cost));
            }
        };
        let heuristic = |polygon: u32| point(polygon).distance(goal) * scale;
        find_corridor(
            start_polygon,
            goal_polygon,
            nav_mesh.polygons().len(),
            neighbours,
            heuristic,
        )
        .map(|corridor| corridor.polygons)
    }
}

#[cfg(test)]
#[path = "tests/query/mod.rs"]
mod tests;
