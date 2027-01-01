//! CPU polygon clipping of textured 2D skeletal triangles against convex or
//! concave [`super::ClippingAttachment2D`] masks (capped at
//! [`super::MAX_CLIPPING_VERTICES_2D`]).

use acacia_core::engine::script_slice;
use core::ops::Range;

use acacia_core::Geometry2D;
use glam::Vec2;

use super::types::MAX_CLIPPING_VERTICES_2D;

const AREA_EPSILON: f32 = 1e-6;
const EDGE_EPSILON: f32 = 1e-6;

#[derive(Debug, Clone, Copy)]
struct ClipVert {
    pos: Vec2,
    uv: Vec2,
}

/// CPU triangle clipper for [`super::ClippingAttachment2D`].
///
/// Convex masks and [`Self::clip_triangles`] reuse flat internal vertex and
/// range buffers without per-frame heap allocation; concave masks triangulate
/// into the flat region buffer through `earcutr::earcut`.
#[derive(Debug, Default, Clone)]
pub struct SkeletonClipper2D {
    active: bool,
    end_slot: Option<u16>,
    clip_polygon: Vec<Vec2>,
    region_vertices: Vec<Vec2>,
    region_ranges: Vec<Range<usize>>,
    earcut_flat: Vec<f64>,
    stage_a: Vec<ClipVert>,
    stage_b: Vec<ClipVert>,
}

impl SkeletonClipper2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn end_slot(&self) -> Option<u16> {
        self.end_slot
    }

    /// Activates clipping with `polygon` (in skeleton/world space, at most
    /// [`MAX_CLIPPING_VERTICES_2D`] vertices) until `end_slot` finishes drawing
    /// (`None` clips through the remainder of the skeleton's draw order).
    /// Returns `false` and leaves clipping inactive if `polygon` is invalid,
    /// exceeds the vertex cap, has zero area, or fails triangulation.
    pub fn begin_clip(&mut self, polygon: &[Vec2], end_slot: Option<u16>) -> bool {
        self.end_clip();
        if polygon.len() < 3 || polygon.len() > MAX_CLIPPING_VERTICES_2D || polygon.iter().any(|p| !p.is_finite()) {
            return false;
        }
        let area = Geometry2D::polygon_signed_area(script_slice(polygon));
        if !area.is_finite() || area.abs() <= AREA_EPSILON {
            return false;
        }

        self.clip_polygon.clear();
        self.clip_polygon.extend_from_slice(polygon);
        if Geometry2D::is_polygon_clockwise(script_slice(&self.clip_polygon)) {
            self.clip_polygon.reverse();
        }
        dedup_adjacent_ring(&mut self.clip_polygon);
        if self.clip_polygon.len() < 3 {
            self.clip_polygon.clear();
            return false;
        }

        self.region_vertices.clear();
        self.region_ranges.clear();
        if is_ccw_convex(&self.clip_polygon) {
            let len = self.clip_polygon.len();
            self.region_vertices.extend_from_slice(&self.clip_polygon);
            self.region_ranges.push(0..len);
        } else {
            self.earcut_flat.clear();
            self.earcut_flat.reserve(self.clip_polygon.len() * 2);
            for &p in &self.clip_polygon {
                self.earcut_flat.push(f64::from(p.x));
                self.earcut_flat.push(f64::from(p.y));
            }
            let Ok(triangles) = earcutr::earcut(&self.earcut_flat, &[], 2) else {
                self.clip_polygon.clear();
                return false;
            };
            if triangles.len() < 3 || !triangles.len().is_multiple_of(3) {
                self.clip_polygon.clear();
                return false;
            }
            for &[i0, i1, i2] in triangles.as_chunks::<3>().0 {
                let (Some(&a), Some(&b), Some(&c)) = (
                    self.clip_polygon.get(i0),
                    self.clip_polygon.get(i1),
                    self.clip_polygon.get(i2),
                ) else {
                    self.end_clip();
                    return false;
                };
                let cross = (b - a).perp_dot(c - a);
                if cross.abs() <= AREA_EPSILON {
                    continue;
                }
                let start = self.region_vertices.len();
                if cross > 0.0 {
                    self.region_vertices.extend_from_slice(&[a, b, c]);
                } else {
                    self.region_vertices.extend_from_slice(&[a, c, b]);
                }
                self.region_ranges.push(start..(start + 3));
            }
        }

        if self.region_ranges.is_empty() {
            self.end_clip();
            return false;
        }
        self.active = true;
        self.end_slot = end_slot;
        true
    }

    /// Ends active clipping if `slot_index` matches [`Self::end_slot`].
    pub fn finish_slot(&mut self, slot_index: u16) {
        if self.active && self.end_slot == Some(slot_index) {
            self.end_clip();
        }
    }

    /// Immediately clears any active clipping mask while keeping internal buffer capacities.
    pub fn end_clip(&mut self) {
        self.active = false;
        self.end_slot = None;
        self.clip_polygon.clear();
        self.region_vertices.clear();
        self.region_ranges.clear();
    }

    /// Clips indexed triangles `(positions, uvs, indices)` against the active
    /// clipping mask, writing surviving vertices, barycentrically interpolated
    /// UVs, and triangle indices into `out_positions`, `out_uvs`, and
    /// `out_indices`. When inactive, copies valid input geometry verbatim.
    pub fn clip_triangles(
        &mut self,
        positions: &[Vec2],
        uvs: &[Vec2],
        indices: &[u16],
        out_positions: &mut Vec<Vec2>,
        out_uvs: &mut Vec<Vec2>,
        out_indices: &mut Vec<u16>,
    ) {
        out_positions.clear();
        out_uvs.clear();
        out_indices.clear();

        if positions.len() != uvs.len() || indices.len() < 3 {
            return;
        }

        if !self.active {
            if positions.len() > usize::from(u16::MAX) {
                return;
            }
            out_positions.extend_from_slice(positions);
            out_uvs.extend_from_slice(uvs);
            for &[t0, t1, t2] in indices.as_chunks::<3>().0 {
                let (i0, i1, i2) = (usize::from(t0), usize::from(t1), usize::from(t2));
                if i0 < positions.len() && i1 < positions.len() && i2 < positions.len() {
                    out_indices.extend_from_slice(&[t0, t1, t2]);
                }
            }
            return;
        }

        for &[t0, t1, t2] in indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (usize::from(t0), usize::from(t1), usize::from(t2));
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                continue;
            }
            let base_tri = [
                ClipVert {
                    pos: positions[i0],
                    uv: uvs[i0],
                },
                ClipVert {
                    pos: positions[i1],
                    uv: uvs[i1],
                },
                ClipVert {
                    pos: positions[i2],
                    uv: uvs[i2],
                },
            ];

            for region_idx in 0..self.region_ranges.len() {
                let range = self.region_ranges[region_idx].clone();
                let region_len = range.len();
                self.stage_a.clear();
                self.stage_a.extend_from_slice(&base_tri);

                for e in 0..region_len {
                    if self.stage_a.is_empty() {
                        break;
                    }
                    let edge_start = self.region_vertices[range.start + e];
                    let edge_end = self.region_vertices[range.start + (e + 1) % region_len];
                    clip_against_ccw_half_plane(&self.stage_a, edge_start, edge_end, &mut self.stage_b);
                    core::mem::swap(&mut self.stage_a, &mut self.stage_b);
                }

                if self.stage_a.len() < 3 {
                    continue;
                }
                if out_positions.len() + self.stage_a.len() > usize::from(u16::MAX) {
                    return;
                }
                let base_vertex = out_positions.len() as u16;
                for v in &self.stage_a {
                    out_positions.push(v.pos);
                    out_uvs.push(v.uv);
                }
                for k in 1..(self.stage_a.len() as u16 - 1) {
                    out_indices.extend_from_slice(&[base_vertex, base_vertex + k, base_vertex + k + 1]);
                }
            }
        }
    }
}

fn clip_against_ccw_half_plane(input: &[ClipVert], edge_start: Vec2, edge_end: Vec2, output: &mut Vec<ClipVert>) {
    output.clear();
    let Some(&last) = input.last() else {
        return;
    };
    let edge = edge_end - edge_start;
    let signed_dist = |p: Vec2| edge.perp_dot(p - edge_start);

    let mut prev = last;
    let mut prev_dist = signed_dist(prev.pos);
    let mut prev_inside = prev_dist >= -EDGE_EPSILON;

    for &curr in input {
        let curr_dist = signed_dist(curr.pos);
        let curr_inside = curr_dist >= -EDGE_EPSILON;

        if curr_inside {
            if !prev_inside {
                output.push(intersect_edge(prev, curr, prev_dist, curr_dist));
            }
            output.push(curr);
        } else if prev_inside {
            output.push(intersect_edge(prev, curr, prev_dist, curr_dist));
        }

        prev = curr;
        prev_dist = curr_dist;
        prev_inside = curr_inside;
    }
}

fn intersect_edge(a: ClipVert, b: ClipVert, dist_a: f32, dist_b: f32) -> ClipVert {
    let denom = dist_a - dist_b;
    let t = if denom.abs() > 1e-12 {
        (dist_a / denom).clamp(0.0, 1.0)
    } else {
        0.5
    };
    ClipVert {
        pos: a.pos.lerp(b.pos, t),
        uv: a.uv.lerp(b.uv, t),
    }
}

fn dedup_adjacent_ring(points: &mut Vec<Vec2>) {
    points.dedup_by(|a, b| (*a - *b).length_squared() <= EDGE_EPSILON * EDGE_EPSILON);
    while points.len() >= 2
        && (points[0] - *points.last().expect("len >= 2")).length_squared() <= EDGE_EPSILON * EDGE_EPSILON
    {
        points.pop();
    }
}

fn is_ccw_convex(poly: &[Vec2]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let c = poly[(i + 2) % n];
        if (b - a).perp_dot(c - b) < -EDGE_EPSILON {
            return false;
        }
    }
    true
}
