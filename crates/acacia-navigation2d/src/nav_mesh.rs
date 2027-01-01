//! The XY navmesh: convex polygons linked across their shared edges, labelled
//! by connected component, and indexed by a point grid for locating
//! positions.

use std::collections::HashMap;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::MAX_AREAS;
use glam::Vec2;
use smallvec::{SmallVec, smallvec};

use crate::bake::BakeError2D;

/// How far outside a polygon edge a point may lie and still count as inside.
pub(crate) const EDGE_EPSILON: f32 = 1e-4;

/// One convex polygon of a [`NavMesh2D`], wound counter-clockwise.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshPolygon2D {
    /// Indices into [`NavMesh2D::vertices`], counter-clockwise.
    pub vertex_indices: SmallVec<[u32; 6]>,
    /// The polygon across each edge, or [`Self::SENTINEL`] for a wall. Edge
    /// `i` runs from vertex `i` to vertex `i + 1`.
    pub neighbors: SmallVec<[u32; 6]>,
    /// Area index, which picks the traversal cost.
    pub area: u8,
}

impl NavMeshPolygon2D {
    /// Marks an edge with no polygon across it.
    pub const SENTINEL: u32 = u32::MAX;
}

/// A navmesh in the XY plane for one agent type.
#[derive(Clone, Debug)]
pub struct NavMesh2D {
    agent_type_id: NavAgentTypeId,
    pub(crate) agent_radius: f32,
    pub(crate) max_verts_per_poly: u8,
    vertices: Vec<Vec2>,
    polygons: Vec<NavMeshPolygon2D>,
    centroids: Vec<Vec2>,
    components: Vec<u32>,
    /// Bit `a` is set when some polygon has area `a`.
    areas: u64,
    bounds: (Vec2, Vec2),
    grid: PointGrid,
}

impl NavMesh2D {
    /// Build a navmesh from convex, counter-clockwise polygons and their area
    /// indices. Polygons that share an edge are linked across it; vertices are
    /// shared by exact position, so neighbouring polygons must use the same
    /// coordinates for the edge they share.
    pub fn from_convex_polygons(
        agent_type_id: NavAgentTypeId,
        polygons: &[(Vec<Vec2>, u8)],
    ) -> Result<Self, BakeError2D> {
        if polygons.is_empty() {
            return Err(BakeError2D::NoWalkableArea);
        }
        let mut vertices: Vec<Vec2> = Vec::new();
        let mut vertex_ids: HashMap<(u32, u32), u32> = HashMap::new();
        let mut built = Vec::with_capacity(polygons.len());
        let mut areas = 0_u64;
        for (index, (points, area)) in polygons.iter().enumerate() {
            if usize::from(*area) >= MAX_AREAS || !is_convex_ccw(points) {
                return Err(BakeError2D::InvalidPolygon { index });
            }
            let vertex_indices: SmallVec<[u32; 6]> = points
                .iter()
                .map(|&point| {
                    // Adding zero folds -0.0 into 0.0 before the bits are compared.
                    let key = ((point.x + 0.0).to_bits(), (point.y + 0.0).to_bits());
                    *vertex_ids.entry(key).or_insert_with(|| {
                        vertices.push(point);
                        (vertices.len() - 1) as u32
                    })
                })
                .collect();
            let repeats = (0..vertex_indices.len()).any(|i| vertex_indices[i + 1..].contains(&vertex_indices[i]));
            if repeats {
                return Err(BakeError2D::InvalidPolygon { index });
            }
            areas |= 1_u64 << area;
            built.push(NavMeshPolygon2D {
                neighbors: smallvec![NavMeshPolygon2D::SENTINEL; vertex_indices.len()],
                vertex_indices,
                area: *area,
            });
        }
        link_neighbors(&mut built)?;

        let centroids = built
            .iter()
            .map(|polygon| {
                let sum: Vec2 = polygon
                    .vertex_indices
                    .iter()
                    .map(|&vertex| vertices[vertex as usize])
                    .sum();
                sum / polygon.vertex_indices.len() as f32
            })
            .collect();
        let components = label_components(&built);
        let boxes: Vec<(Vec2, Vec2)> = built
            .iter()
            .map(|polygon| {
                polygon.vertex_indices.iter().fold(
                    (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
                    |(min, max), &vertex| {
                        let point = vertices[vertex as usize];
                        (min.min(point), max.max(point))
                    },
                )
            })
            .collect();
        let bounds = boxes
            .iter()
            .fold(boxes[0], |(min, max), &(low, high)| (min.min(low), max.max(high)));
        let grid = PointGrid::new(bounds, &boxes);
        Ok(Self {
            agent_type_id,
            agent_radius: 0.0,
            max_verts_per_poly: polygons
                .iter()
                .map(|(points, _)| points.len().min(255) as u8)
                .max()
                .unwrap_or(3),
            vertices,
            polygons: built,
            centroids,
            components,
            areas,
            bounds,
            grid,
        })
    }

    /// The agent type this navmesh was built for.
    pub fn agent_type_id(&self) -> NavAgentTypeId {
        self.agent_type_id
    }

    /// Every vertex, shared between the polygons that use it.
    pub fn vertices(&self) -> &[Vec2] {
        &self.vertices
    }

    /// Every polygon.
    pub fn polygons(&self) -> &[NavMeshPolygon2D] {
        &self.polygons
    }

    /// The smallest box holding every vertex, as `(min, max)`.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        self.bounds
    }

    /// The connected component of `polygon`: two polygons share a label when
    /// a chain of shared edges joins them. [`NavMeshPolygon2D::SENTINEL`] for
    /// an index out of range.
    pub fn component_of(&self, polygon: u32) -> u32 {
        self.components
            .get(polygon as usize)
            .copied()
            .unwrap_or(NavMeshPolygon2D::SENTINEL)
    }

    /// The polygon holding `point`, the lowest index when it lies on an edge
    /// that several polygons share.
    pub fn locate(&self, point: Vec2) -> Option<u32> {
        self.grid
            .polygons_at(point)
            .iter()
            .copied()
            .find(|&polygon| self.contains(polygon, point))
    }

    /// The point of the navmesh closest to `point` and its polygon: `point`
    /// itself when it lies on the navmesh, otherwise the closest point on a
    /// polygon edge, within `max_distance`.
    pub fn closest_point(&self, point: Vec2, max_distance: f32) -> Option<(u32, Vec2)> {
        self.closest_point_where(point, max_distance, |_| true)
    }

    /// [`Self::closest_point`] over the polygons `accept` takes.
    pub(crate) fn closest_point_where(
        &self,
        point: Vec2,
        max_distance: f32,
        accept: impl Fn(u32) -> bool,
    ) -> Option<(u32, Vec2)> {
        let holder = self
            .grid
            .polygons_at(point)
            .iter()
            .copied()
            .find(|&polygon| self.contains(polygon, point) && accept(polygon));
        if let Some(polygon) = holder {
            return Some((polygon, point));
        }
        let max_distance = max_distance.max(0.0);
        let reach = Vec2::splat(max_distance);
        let mut candidates = Vec::new();
        self.grid.polygons_in(point - reach, point + reach, &mut candidates);
        let mut best: Option<(u32, Vec2, f32)> = None;
        for polygon in candidates.into_iter().filter(|&polygon| accept(polygon)) {
            let closest = self
                .edges(polygon)
                .map(|(a, b)| closest_on_segment(a, b, point))
                .min_by(|a, b| point.distance_squared(*a).total_cmp(&point.distance_squared(*b)))
                .expect("a polygon has at least three edges");
            let distance = point.distance(closest);
            if distance <= max_distance && best.is_none_or(|(_, _, nearest)| distance < nearest) {
                best = Some((polygon, closest, distance));
            }
        }
        best.map(|(polygon, closest, _)| (polygon, closest))
    }

    /// The average of `polygon`'s vertices.
    pub(crate) fn centroid(&self, polygon: u32) -> Vec2 {
        self.centroids[polygon as usize]
    }

    /// Bit `a` is set when some polygon has area `a`.
    pub(crate) fn areas(&self) -> u64 {
        self.areas
    }

    /// Whether `point` lies in `polygon`, within [`EDGE_EPSILON`] of its edges.
    pub(crate) fn contains(&self, polygon: u32, point: Vec2) -> bool {
        self.edges(polygon).all(|(a, b)| {
            let edge = b - a;
            edge.perp_dot(point - a) >= -EDGE_EPSILON * edge.length()
        })
    }

    /// The edges of `polygon` as `(from, to)`, counter-clockwise; edge `i`
    /// leads to `neighbors[i]`.
    pub(crate) fn edges(&self, polygon: u32) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        let indices = &self.polygons[polygon as usize].vertex_indices;
        let count = indices.len();
        (0..count).map(move |i| {
            (
                self.vertices[indices[i] as usize],
                self.vertices[indices[(i + 1) % count] as usize],
            )
        })
    }

    /// Approximate in-memory size of the mesh's primary buffers in bytes.
    pub(crate) fn estimated_bytes(&self) -> u64 {
        let vertex_bytes = std::mem::size_of_val(self.vertices.as_slice()) as u64;
        let polygon_bytes = std::mem::size_of_val(self.polygons.as_slice()) as u64;
        let centroid_bytes = std::mem::size_of_val(self.centroids.as_slice()) as u64;
        let component_bytes = std::mem::size_of_val(self.components.as_slice()) as u64;
        vertex_bytes + polygon_bytes + centroid_bytes + component_bytes
    }
}

/// Bake-time statistics for a loaded 2D navmesh. Returned by
/// [`crate::NavigationWorld2D::nav_mesh_stats`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavMeshStats2D {
    pub vertex_count: u32,
    pub polygon_count: u32,
    /// Approximate in-memory size of the navmesh in bytes. Sums the backing
    /// vertex, polygon, centroid and component buffers; does not include `Arc`
    /// overhead or the point-grid buckets.
    pub estimated_bytes: u64,
    pub bounds_min: Vec2,
    pub bounds_max: Vec2,
}

/// Twice the signed area of `points` in `f64`, translated to `points[0]` so
/// small polygons away from the origin do not lose precision to cancellation.
fn twice_area_f64(points: &[Vec2]) -> f64 {
    let origin = points[0].as_dvec2();
    points[1..]
        .windows(2)
        .map(|pair| (pair[0].as_dvec2() - origin).perp_dot(pair[1].as_dvec2() - origin))
        .sum()
}

/// Whether `points` form a convex polygon with positive area, wound
/// counter-clockwise. Collinear vertices are allowed.
fn is_convex_ccw(points: &[Vec2]) -> bool {
    let count = points.len();
    if count < 3 || !points.iter().all(|point| point.is_finite()) {
        return false;
    }
    if twice_area_f64(points) <= 0.0 {
        return false;
    }
    (0..count).all(|i| {
        let a = points[i].as_dvec2();
        let edge = points[(i + 1) % count].as_dvec2() - a;
        let tolerance = -f64::from(EDGE_EPSILON) * edge.length();
        points
            .iter()
            .all(|&point| edge.perp_dot(point.as_dvec2() - a) >= tolerance)
    })
}

/// Link every edge to the polygon that runs it the other way. Two polygons
/// running the same edge the same way overlap, which is an error.
fn link_neighbors(polygons: &mut [NavMeshPolygon2D]) -> Result<(), BakeError2D> {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for (index, polygon) in polygons.iter().enumerate() {
        let indices = &polygon.vertex_indices;
        for i in 0..indices.len() {
            let edge = (indices[i], indices[(i + 1) % indices.len()]);
            if edges.insert(edge, index as u32).is_some() {
                return Err(BakeError2D::InvalidPolygon { index });
            }
        }
    }
    for polygon in polygons.iter_mut() {
        let count = polygon.vertex_indices.len();
        for i in 0..count {
            let reversed = (polygon.vertex_indices[(i + 1) % count], polygon.vertex_indices[i]);
            if let Some(&neighbor) = edges.get(&reversed) {
                polygon.neighbors[i] = neighbor;
            }
        }
    }
    Ok(())
}

/// Label each polygon with its connected component, numbered from 0 in the
/// order of each component's lowest polygon.
fn label_components(polygons: &[NavMeshPolygon2D]) -> Vec<u32> {
    let mut labels = vec![NavMeshPolygon2D::SENTINEL; polygons.len()];
    let mut next = 0;
    let mut stack = Vec::new();
    for seed in 0..polygons.len() {
        if labels[seed] != NavMeshPolygon2D::SENTINEL {
            continue;
        }
        labels[seed] = next;
        stack.push(seed as u32);
        while let Some(polygon) = stack.pop() {
            for &neighbor in &polygons[polygon as usize].neighbors {
                if neighbor != NavMeshPolygon2D::SENTINEL && labels[neighbor as usize] == NavMeshPolygon2D::SENTINEL {
                    labels[neighbor as usize] = next;
                    stack.push(neighbor);
                }
            }
        }
        next += 1;
    }
    labels
}

fn closest_on_segment(a: Vec2, b: Vec2, point: Vec2) -> Vec2 {
    let edge = b - a;
    let t = ((point - a).dot(edge) / edge.length_squared()).clamp(0.0, 1.0);
    a + edge * t
}

/// A uniform grid over the navmesh bounds. Each cell lists, in ascending
/// order, the polygons whose box (grown by [`EDGE_EPSILON`]) touches it.
#[derive(Clone, Debug)]
struct PointGrid {
    origin: Vec2,
    cells_per_unit: Vec2,
    side: usize,
    /// Cell `i` holds `polygons[starts[i]..starts[i + 1]]`.
    starts: Vec<u32>,
    polygons: Vec<u32>,
}

impl PointGrid {
    /// About one polygon per cell: a square grid of `ceil(sqrt(n))` cells a
    /// side.
    fn new(bounds: (Vec2, Vec2), boxes: &[(Vec2, Vec2)]) -> Self {
        let side = (boxes.len() as f32).sqrt().ceil().max(1.0) as usize;
        let mut grid = Self {
            origin: bounds.0,
            cells_per_unit: Vec2::splat(side as f32) / (bounds.1 - bounds.0),
            side,
            starts: vec![0; side * side + 1],
            polygons: Vec::new(),
        };
        let grow = Vec2::splat(EDGE_EPSILON);
        let ranges: Vec<_> = boxes
            .iter()
            .map(|&(min, max)| (grid.cell(min - grow), grid.cell(max + grow)))
            .collect();
        for &(low, high) in &ranges {
            for cell in grid.cells(low, high) {
                grid.starts[cell + 1] += 1;
            }
        }
        for cell in 0..side * side {
            grid.starts[cell + 1] += grid.starts[cell];
        }
        let mut cursor = grid.starts.clone();
        grid.polygons = vec![0; grid.starts[side * side] as usize];
        for (polygon, &(low, high)) in ranges.iter().enumerate() {
            for cell in grid.cells(low, high) {
                grid.polygons[cursor[cell] as usize] = polygon as u32;
                cursor[cell] += 1;
            }
        }
        grid
    }

    /// The `(column, row)` of the cell holding `point`, clamped to the grid.
    fn cell(&self, point: Vec2) -> (usize, usize) {
        let cell = ((point - self.origin) * self.cells_per_unit).floor();
        let last = (self.side - 1) as f32;
        (cell.x.clamp(0.0, last) as usize, cell.y.clamp(0.0, last) as usize)
    }

    /// Cell indices of the block from `low` to `high`, both included.
    fn cells(&self, low: (usize, usize), high: (usize, usize)) -> impl Iterator<Item = usize> + use<> {
        let side = self.side;
        (low.1..=high.1).flat_map(move |row| (low.0..=high.0).map(move |column| row * side + column))
    }

    fn slot(&self, cell: usize) -> &[u32] {
        &self.polygons[self.starts[cell] as usize..self.starts[cell + 1] as usize]
    }

    fn polygons_at(&self, point: Vec2) -> &[u32] {
        let (column, row) = self.cell(point);
        self.slot(row * self.side + column)
    }

    /// Every polygon listed in a cell the box from `min` to `max` touches,
    /// ascending and without repeats.
    fn polygons_in(&self, min: Vec2, max: Vec2, out: &mut Vec<u32>) {
        for cell in self.cells(self.cell(min), self.cell(max)) {
            out.extend_from_slice(self.slot(cell));
        }
        out.sort_unstable();
        out.dedup();
    }
}

#[cfg(test)]
#[path = "tests/nav_mesh/mod.rs"]
mod tests;
