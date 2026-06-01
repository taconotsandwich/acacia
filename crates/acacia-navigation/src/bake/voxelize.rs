//! Stage 1 of the Recast pipeline: rasterize input triangles into a solid-span
//! [`Heightfield`], filter spans by slope and clearance, then collapse the
//! result into a [`CompactHeightfield`] consumed by region building.
//!
//! Algorithm (following Mononen 2009):
//!
//! 1. Compute the voxel grid (cell counts `width`, `height` in XZ; cell size
//!    `cs`; cell height `ch`).
//! 2. For each input triangle:
//!    * compute the triangle's AABB clipped to the bake bounds,
//!    * for every grid column whose XZ footprint overlaps the AABB, clip the
//!      triangle against the column's four side planes (using a Sutherland-
//!      Hodgman style poly clipper),
//!    * compute the clipped polygon's vertical extent and add a single span
//!      covering `[smin, smax]` to the column.
//! 3. Merge overlapping / touching spans within each column.
//! 4. Mark a span as walkable iff (a) the source triangle's slope is at most
//!    `agent_type.max_slope`, and (b) there is at least `agent_type.height`
//!    of clearance above it before the next solid span starts.
//! 5. Apply obstacles by marking spans whose XZ position lies inside an
//!    expanded obstacle footprint as non-walkable.
//! 6. Collapse to the [`CompactHeightfield`]: one cell per walkable span top,
//!    with cardinal-direction neighbors connecting spans whose floor differs
//!    by less than `step_height`.

#![allow(clippy::too_many_arguments)]

use glam::Vec3;

use super::{BakeObstacle, BakeSurface, NavMeshBakeSettings};
use crate::agent_type::AgentType;
use crate::area::{AREA_NOT_WALKABLE, AREA_WALKABLE};
use crate::obstacle::ObstacleShape;

/// A single solid span in a heightfield column.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Span {
    /// Bottom of the solid span (in cell-height units, relative to `bmin.y`).
    pub smin: u16,
    /// Top of the solid span (in cell-height units, relative to `bmin.y`).
    pub smax: u16,
    /// Area tag for the span (default [`AREA_WALKABLE`]).
    pub area: u8,
    /// Whether this span is walkable given slope and clearance filters.
    pub walkable: bool,
}

/// Voxelized heightfield produced from input surface triangles. One column per
/// `(x, z)` grid cell; columns hold spans sorted by `smin`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Heightfield {
    /// Grid extent along X (number of columns).
    pub width: i32,
    /// Grid extent along Z (number of columns).
    pub height: i32,
    /// World-space AABB minimum.
    pub bmin: Vec3,
    /// World-space AABB maximum.
    pub bmax: Vec3,
    /// Cell size in world units (horizontal).
    pub cs: f32,
    /// Cell height in world units (vertical).
    pub ch: f32,
    /// Spans for each column, indexed `z * width + x`.
    pub spans: Vec<Vec<Span>>,
}

impl Heightfield {
    /// Column index for `(x, z)`. Caller guarantees the indices are in range.
    #[inline]
    pub(crate) fn col_index(&self, x: i32, z: i32) -> usize {
        (z * self.width + x) as usize
    }
}

/// Direction offsets for the 4 cardinal neighbors. Order: +x, -x, +z, -z. The
/// stage-2/3 pipeline uses the same convention so direction indices can be
/// shared.
pub(crate) const DIR_DX: [i32; 4] = [1, -1, 0, 0];
pub(crate) const DIR_DZ: [i32; 4] = [0, 0, 1, -1];

/// Sentinel encoded into [`CompactSpan::neighbors`] to indicate "no neighbor in
/// this direction" (boundary or non-walkable).
pub(crate) const NEIGHBOR_NONE: u32 = u32::MAX;

/// A single walkable surface in the compact heightfield. Each compact span
/// represents the top of a solid heightfield span that survived the slope /
/// clearance / step-height filters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CompactSpan {
    /// Column index (`z * width + x`).
    pub col: u32,
    /// Floor height in cell-height units (the original `Span::smax`).
    pub y: u16,
    /// Index of the neighbor compact span across each cardinal edge, or
    /// [`NEIGHBOR_NONE`].
    pub neighbors: [u32; 4],
    /// Area tag inherited from the underlying span.
    pub area: u8,
    /// Region id assigned by [`super::region::build_regions`]. 0 = unassigned.
    pub region_id: u16,
    /// Distance-field value (cell-units). Filled in by region building.
    pub dist: u16,
}

/// Compact representation of the walkable surface. Stage 2 (region building)
/// and beyond operate on this; the original [`Heightfield`] is kept only for
/// detail-mesh sampling.
#[derive(Clone, Debug, Default)]
pub(crate) struct CompactHeightfield {
    /// Grid extent along X.
    pub width: i32,
    /// Grid extent along Z.
    pub height: i32,
    /// World-space AABB minimum.
    pub bmin: Vec3,
    /// Cell size in world units (horizontal).
    pub cs: f32,
    /// Cell height in world units (vertical).
    pub ch: f32,
    /// Spans in row-major column order. `cells[col].0` is the first span index
    /// for the column; `cells[col].1` is the count.
    pub cells: Vec<(u32, u32)>,
    /// Per-walkable-span data (parallel arrays not used to keep call sites
    /// readable; access cost is the same).
    pub spans: Vec<CompactSpan>,
}

impl CompactHeightfield {
    /// First span index and count for the column at `(x, z)`. Returns
    /// `(0, 0)` for out-of-range columns.
    #[inline]
    pub(crate) fn column(&self, x: i32, z: i32) -> (u32, u32) {
        if x < 0 || z < 0 || x >= self.width || z >= self.height {
            return (0, 0);
        }
        self.cells[(z * self.width + x) as usize]
    }
}

/// Voxelize input surfaces into a [`Heightfield`] and then collapse to a
/// [`CompactHeightfield`]. Obstacles are carved (spans inside their expanded
/// footprint marked non-walkable) before collapse.
pub(crate) fn voxelize(
    surfaces: &[BakeSurface],
    obstacles: &[BakeObstacle],
    agent_type: &AgentType,
    settings: &NavMeshBakeSettings,
    bmin: Vec3,
    bmax: Vec3,
) -> (Heightfield, CompactHeightfield) {
    // Both granularities are validated as positive and finite by
    // `NavMeshBuilder::bake` before reaching the voxelizer; no clamping
    // required here.
    let cs = settings.cell_size;
    let ch = settings.cell_height;
    let width = (((bmax.x - bmin.x) / cs).ceil() as i32).max(1);
    let height = (((bmax.z - bmin.z) / cs).ceil() as i32).max(1);

    let mut hf = Heightfield {
        width,
        height,
        bmin,
        bmax,
        cs,
        ch,
        spans: vec![Vec::new(); (width * height) as usize],
    };

    // Stage 1a: rasterize triangles.
    for surface in surfaces {
        let area = surface.area_override.unwrap_or(AREA_WALKABLE);
        rasterize_surface(&mut hf, surface, area, agent_type, settings);
    }

    // Stage 1b: apply slope / clearance to flag walkability.
    apply_clearance(&mut hf, agent_type);

    // Stage 1c: carve obstacles by zero-ing walkability in the expanded
    // footprint.
    if !obstacles.is_empty() {
        let radius = agent_type.radius.max(0.0);
        for obstacle in obstacles {
            carve_obstacle(&mut hf, obstacle, radius);
        }
    }

    // Stage 1d: collapse to compact heightfield with step-height connectivity.
    let chf = build_compact(&hf, agent_type);

    (hf, chf)
}

/// Compute an axis-aligned bounding box of all triangles in the supplied
/// surfaces, expanded slightly to ensure the rasterizer touches edge cells.
pub(crate) fn compute_bounds(surfaces: &[BakeSurface]) -> Option<(Vec3, Vec3)> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    let mut any = false;
    for surface in surfaces {
        for v in &surface.vertices {
            min = min.min(*v);
            max = max.max(*v);
            any = true;
        }
    }
    if !any {
        return None;
    }
    // Pad slightly so triangles at the boundary still rasterize.
    let pad = Vec3::splat(0.1);
    Some((min - pad, max + pad))
}

// ---------------------------------------------------------------------------
// Triangle rasterization
// ---------------------------------------------------------------------------

fn rasterize_surface(
    hf: &mut Heightfield,
    surface: &BakeSurface,
    area: u8,
    agent: &AgentType,
    settings: &NavMeshBakeSettings,
) {
    let cos_max_slope = agent.max_slope.cos().max(0.0);
    for tri in surface.indices.chunks_exact(3) {
        let a = match surface.vertices.get(tri[0] as usize) {
            Some(v) => *v,
            None => continue,
        };
        let b = match surface.vertices.get(tri[1] as usize) {
            Some(v) => *v,
            None => continue,
        };
        let c = match surface.vertices.get(tri[2] as usize) {
            Some(v) => *v,
            None => continue,
        };

        // Compute triangle normal. Degenerate triangles are skipped.
        let edge1 = b - a;
        let edge2 = c - a;
        let normal_raw = edge1.cross(edge2);
        let normal_len = normal_raw.length();
        if normal_len < 1e-8 {
            continue;
        }
        let normal = normal_raw / normal_len;
        // Slope check. Spec section 4: "slopes steeper than `max_slope` are
        // non-walkable" -- one-sided, only upward-facing triangles qualify.
        // When `two_sided_surfaces` is enabled we fall back to the Recast
        // behavior that accepts either orientation via `normal.y.abs()`.
        let walkable_slope = if settings.two_sided_surfaces {
            normal.y.abs() >= cos_max_slope
        } else {
            normal.y >= cos_max_slope
        };
        let span_area = if walkable_slope {
            area
        } else {
            AREA_NOT_WALKABLE
        };

        rasterize_triangle(hf, a, b, c, span_area, walkable_slope);
    }
}

/// Rasterize a single triangle into vertical heightfield spans by sweeping the
/// grid columns whose XZ AABB the triangle overlaps. The triangle is clipped
/// against each column's four side planes and the vertical extent of the
/// clipped polygon becomes a single solid span.
fn rasterize_triangle(hf: &mut Heightfield, a: Vec3, b: Vec3, c: Vec3, area: u8, walkable: bool) {
    let cs = hf.cs;
    let ch = hf.ch;
    let bmin = hf.bmin;
    let bmax = hf.bmax;

    // Triangle AABB in world space; reject when fully outside bake bounds.
    let tmin = a.min(b).min(c);
    let tmax = a.max(b).max(c);
    if tmax.x < bmin.x || tmax.z < bmin.z || tmax.y < bmin.y {
        return;
    }
    if tmin.x > bmax.x || tmin.z > bmax.z || tmin.y > bmax.y {
        return;
    }

    // Project AABB into the grid.
    let x0 = (((tmin.x - bmin.x) / cs).floor() as i32).clamp(0, hf.width - 1);
    let x1 = (((tmax.x - bmin.x) / cs).floor() as i32).clamp(0, hf.width - 1);
    let z0 = (((tmin.z - bmin.z) / cs).floor() as i32).clamp(0, hf.height - 1);
    let z1 = (((tmax.z - bmin.z) / cs).floor() as i32).clamp(0, hf.height - 1);

    // Scratch buffers for the row-then-column clipper.
    let mut row_buf: Vec<Vec3> = Vec::with_capacity(8);
    let mut clip_buf: Vec<Vec3> = Vec::with_capacity(8);
    let mut col_buf: Vec<Vec3> = Vec::with_capacity(8);

    // For each row, clip the triangle into a strip in Z, then clip each column.
    for z in z0..=z1 {
        let cell_z_lo = bmin.z + z as f32 * cs;
        let cell_z_hi = cell_z_lo + cs;

        // Clip against the row strip: z >= cell_z_lo and z <= cell_z_hi.
        row_buf.clear();
        row_buf.extend_from_slice(&[a, b, c]);
        clip_axis(&row_buf, &mut clip_buf, |v| v.z - cell_z_lo, true);
        std::mem::swap(&mut row_buf, &mut clip_buf);
        clip_buf.clear();
        clip_axis(&row_buf, &mut clip_buf, |v| cell_z_hi - v.z, true);
        std::mem::swap(&mut row_buf, &mut clip_buf);
        if row_buf.len() < 3 {
            continue;
        }

        for x in x0..=x1 {
            let cell_x_lo = bmin.x + x as f32 * cs;
            let cell_x_hi = cell_x_lo + cs;

            col_buf.clear();
            col_buf.extend_from_slice(&row_buf);
            clip_buf.clear();
            clip_axis(&col_buf, &mut clip_buf, |v| v.x - cell_x_lo, true);
            std::mem::swap(&mut col_buf, &mut clip_buf);
            clip_buf.clear();
            clip_axis(&col_buf, &mut clip_buf, |v| cell_x_hi - v.x, true);
            std::mem::swap(&mut col_buf, &mut clip_buf);
            if col_buf.len() < 3 {
                continue;
            }

            // Vertical span: min/max Y of the clipped polygon.
            let mut ymin = f32::INFINITY;
            let mut ymax = f32::NEG_INFINITY;
            for v in &col_buf {
                ymin = ymin.min(v.y);
                ymax = ymax.max(v.y);
            }
            if !ymin.is_finite() || !ymax.is_finite() {
                continue;
            }
            let ymin = ymin.max(bmin.y);
            let ymax = ymax.min(bmax.y);
            if ymax < ymin {
                continue;
            }

            // Quantize to cell-height units.
            let smin = (((ymin - bmin.y) / ch).floor() as i32).max(0) as u16;
            let smax_raw = (((ymax - bmin.y) / ch).ceil() as i32).max(smin as i32 + 1);
            let smax = smax_raw.min(u16::MAX as i32) as u16;

            let col_idx = hf.col_index(x, z);
            add_span(
                &mut hf.spans[col_idx],
                Span {
                    smin,
                    smax,
                    area,
                    walkable,
                },
            );
        }
    }
}

/// Sutherland-Hodgman half-plane clip. `dist_fn` evaluates the signed distance
/// from a vertex to the clip plane; positive means "inside". Vertices are
/// emitted into `out`.
fn clip_axis<F: Fn(&Vec3) -> f32>(
    input: &[Vec3],
    out: &mut Vec<Vec3>,
    dist_fn: F,
    _max_side: bool,
) {
    let n = input.len();
    if n == 0 {
        return;
    }
    for i in 0..n {
        let cur = input[i];
        let prev = input[(i + n - 1) % n];
        let d_cur = dist_fn(&cur);
        let d_prev = dist_fn(&prev);
        let cur_in = d_cur >= 0.0;
        let prev_in = d_prev >= 0.0;
        if cur_in {
            if !prev_in {
                let t = d_prev / (d_prev - d_cur);
                let intersection = prev + (cur - prev) * t;
                out.push(intersection);
            }
            out.push(cur);
        } else if prev_in {
            let t = d_prev / (d_prev - d_cur);
            let intersection = prev + (cur - prev) * t;
            out.push(intersection);
        }
    }
}

/// Merge `new_span` into a column. Overlapping or touching spans coalesce into
/// a single span; the higher-priority area / walkability wins for the
/// resulting top surface (the top span dominates because that is what the
/// agent stands on).
fn add_span(column: &mut Vec<Span>, new_span: Span) {
    let mut current = new_span;
    let mut i = 0;
    while i < column.len() {
        let existing = column[i];
        if existing.smax < current.smin {
            // Existing span sits entirely below; keep walking.
            i += 1;
            continue;
        }
        if existing.smin > current.smax {
            // Existing span sits entirely above; we can stop merging.
            break;
        }
        // Overlap: absorb the existing span.
        current.smin = current.smin.min(existing.smin);
        if existing.smax > current.smax {
            // Existing span extends higher than the new one: the top surface
            // belongs to the existing span, so take its area / walkable flag.
            current.smax = existing.smax;
            current.area = existing.area;
            current.walkable = existing.walkable;
        }
        column.remove(i);
    }
    // Insert sorted by smin.
    let pos = column.partition_point(|s| s.smax < current.smin);
    column.insert(pos, current);
}

// ---------------------------------------------------------------------------
// Slope / clearance filtering
// ---------------------------------------------------------------------------

fn apply_clearance(hf: &mut Heightfield, agent: &AgentType) {
    let agent_height_cells = (agent.height / hf.ch).ceil() as u16;
    let agent_height_cells = agent_height_cells.max(1);
    for column in hf.spans.iter_mut() {
        for i in 0..column.len() {
            let span_top = column[i].smax;
            // Find the bottom of the next span above (the ceiling).
            let ceiling = if i + 1 < column.len() {
                column[i + 1].smin
            } else {
                u16::MAX
            };
            if ceiling.saturating_sub(span_top) < agent_height_cells {
                column[i].walkable = false;
                column[i].area = AREA_NOT_WALKABLE;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Obstacle carving (build-time)
// ---------------------------------------------------------------------------

fn carve_obstacle(hf: &mut Heightfield, obstacle: &BakeObstacle, agent_radius: f32) {
    let (center, rot) = obstacle.transform;
    let footprint = obstacle_footprint(&obstacle.shape, agent_radius);

    // For each grid column whose center lies inside the expanded footprint
    // (in local space of the obstacle), mark all spans non-walkable.
    let cs = hf.cs;
    let bmin = hf.bmin;

    // Compute axis-aligned bound of the rotated footprint in world XZ to bound
    // the column loop.
    let half = footprint.half_extents_xz;
    let radius_world = (half.length() + agent_radius).max(half.x).max(half.y);
    let world_min_x = center.x - radius_world;
    let world_max_x = center.x + radius_world;
    let world_min_z = center.z - radius_world;
    let world_max_z = center.z + radius_world;
    let x0 = (((world_min_x - bmin.x) / cs).floor() as i32).clamp(0, hf.width - 1);
    let x1 = (((world_max_x - bmin.x) / cs).floor() as i32).clamp(0, hf.width - 1);
    let z0 = (((world_min_z - bmin.z) / cs).floor() as i32).clamp(0, hf.height - 1);
    let z1 = (((world_max_z - bmin.z) / cs).floor() as i32).clamp(0, hf.height - 1);

    let inv_rot = rot.inverse();
    for z in z0..=z1 {
        for x in x0..=x1 {
            let world_xz = Vec3::new(
                bmin.x + (x as f32 + 0.5) * cs,
                center.y,
                bmin.z + (z as f32 + 0.5) * cs,
            );
            let local = inv_rot * (world_xz - center);
            if inside_local_footprint(&footprint, local, agent_radius) {
                let col_idx = hf.col_index(x, z);
                for span in hf.spans[col_idx].iter_mut() {
                    span.walkable = false;
                    span.area = AREA_NOT_WALKABLE;
                }
            }
        }
    }
}

/// XZ-plane footprint of an obstacle (after rotation is undone).
struct ObstacleFootprint {
    /// Half-extents along the obstacle's local +X / +Z. For cylinders both
    /// equal the radius.
    half_extents_xz: glam::Vec2,
    /// Whether the footprint is round (cylinder) or rectangular (box).
    round: bool,
    /// Vertical half-extent (used to bound which spans are inside the volume).
    #[allow(dead_code)]
    half_height: f32,
}

fn obstacle_footprint(shape: &ObstacleShape, _agent_radius: f32) -> ObstacleFootprint {
    match shape {
        ObstacleShape::Box { half_extents } => ObstacleFootprint {
            half_extents_xz: glam::Vec2::new(half_extents.x, half_extents.z),
            round: false,
            half_height: half_extents.y,
        },
        ObstacleShape::Cylinder { radius, height } => ObstacleFootprint {
            half_extents_xz: glam::Vec2::new(*radius, *radius),
            round: true,
            half_height: *height * 0.5,
        },
    }
}

fn inside_local_footprint(footprint: &ObstacleFootprint, local: Vec3, agent_radius: f32) -> bool {
    if footprint.round {
        let r = footprint.half_extents_xz.x + agent_radius;
        local.x * local.x + local.z * local.z <= r * r
    } else {
        let hx = footprint.half_extents_xz.x + agent_radius;
        let hz = footprint.half_extents_xz.y + agent_radius;
        local.x.abs() <= hx && local.z.abs() <= hz
    }
}

// ---------------------------------------------------------------------------
// Compact heightfield collapse + step-height connectivity
// ---------------------------------------------------------------------------

fn build_compact(hf: &Heightfield, agent: &AgentType) -> CompactHeightfield {
    let step_cells = (agent.step_height / hf.ch).max(0.0).ceil() as u16;
    let step_cells = step_cells.max(1);

    let num_cols = (hf.width * hf.height) as usize;
    let mut cells = vec![(0u32, 0u32); num_cols];
    let mut spans: Vec<CompactSpan> = Vec::new();

    // Pass 1: emit a compact span for the top of each walkable heightfield
    // span. Record column ranges.
    for z in 0..hf.height {
        for x in 0..hf.width {
            let col_idx = hf.col_index(x, z);
            let start = spans.len() as u32;
            for span in &hf.spans[col_idx] {
                if !span.walkable {
                    continue;
                }
                spans.push(CompactSpan {
                    col: col_idx as u32,
                    y: span.smax,
                    neighbors: [NEIGHBOR_NONE; 4],
                    area: span.area,
                    region_id: 0,
                    dist: 0,
                });
            }
            let count = spans.len() as u32 - start;
            cells[col_idx] = (start, count);
        }
    }

    // Pass 2: wire up cardinal neighbor pointers. Two spans are neighbors when
    // the column to the side has a walkable span whose floor differs by at
    // most `step_cells`.
    let cells_snapshot = cells.clone();
    let spans_snapshot = spans.clone();
    for z in 0..hf.height {
        for x in 0..hf.width {
            let col_idx = hf.col_index(x, z);
            let (start, count) = cells_snapshot[col_idx];
            for i in 0..count {
                let span_index = start + i;
                let span_y = spans_snapshot[span_index as usize].y;
                for dir in 0..4 {
                    let nx = x + DIR_DX[dir];
                    let nz = z + DIR_DZ[dir];
                    if nx < 0 || nz < 0 || nx >= hf.width || nz >= hf.height {
                        continue;
                    }
                    let n_col_idx = (nz * hf.width + nx) as usize;
                    let (n_start, n_count) = cells_snapshot[n_col_idx];
                    let mut best: Option<u32> = None;
                    let mut best_dy = u16::MAX;
                    for j in 0..n_count {
                        let n_idx = n_start + j;
                        let n_y = spans_snapshot[n_idx as usize].y;
                        let dy = if n_y >= span_y {
                            n_y - span_y
                        } else {
                            span_y - n_y
                        };
                        if dy <= step_cells && dy < best_dy {
                            best_dy = dy;
                            best = Some(n_idx);
                        }
                    }
                    if let Some(n) = best {
                        spans[span_index as usize].neighbors[dir] = n;
                    }
                }
            }
        }
    }

    CompactHeightfield {
        width: hf.width,
        height: hf.height,
        bmin: hf.bmin,
        cs: hf.cs,
        ch: hf.ch,
        cells,
        spans,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};

    fn quad_surface(corner: Vec3, size: Vec3, y: f32) -> BakeSurface {
        let v0 = Vec3::new(corner.x, y, corner.z);
        let v1 = Vec3::new(corner.x + size.x, y, corner.z);
        let v2 = Vec3::new(corner.x + size.x, y, corner.z + size.z);
        let v3 = Vec3::new(corner.x, y, corner.z + size.z);
        BakeSurface {
            vertices: vec![v0, v1, v2, v3],
            // Upward-facing winding in glam's right-handed coordinate system.
            indices: vec![0, 2, 1, 0, 3, 2],
            area_override: None,
        }
    }

    fn default_settings_with_cs(cs: f32, ch: f32) -> NavMeshBakeSettings {
        NavMeshBakeSettings {
            cell_size: cs,
            cell_height: ch,
            ..Default::default()
        }
    }

    #[test]
    fn voxelize_single_quad_produces_expected_spans() {
        // 4x4 m quad at y=0, cs=1.0. Expect spans in every grid column.
        let surface = quad_surface(Vec3::ZERO, Vec3::new(4.0, 0.0, 4.0), 0.0);
        let agent = AgentType::default();
        let settings = default_settings_with_cs(1.0, 0.2);
        let (bmin, bmax) = compute_bounds(&[surface.clone()]).unwrap();
        let (hf, chf) = voxelize(&[surface], &[], &agent, &settings, bmin, bmax);

        // Every column should have at least one span (the quad is exactly 4x4
        // and bounds are padded so each grid cell sees a fragment of the
        // triangle).
        let mut columns_with_span = 0;
        for col in &hf.spans {
            if !col.is_empty() {
                columns_with_span += 1;
            }
        }
        // We expect at least 16 columns to have spans (the 4x4 quad covers
        // exactly 16 unit cells; padding may grow that slightly).
        assert!(
            columns_with_span >= 16,
            "expected at least 16 columns with spans, got {columns_with_span}"
        );

        // Compact heightfield should also have walkable spans.
        assert!(!chf.spans.is_empty(), "compact heightfield is empty");
    }

    #[test]
    fn voxelize_slope_marks_non_walkable_above_max_slope() {
        // 60-degree ramp: rises 1m over 1m in X. Slope = atan(1) = 45 degrees;
        // we need steeper than max_slope to fail. Use rise/run = sqrt(3) for
        // ~60 degrees.
        let dy = (3.0_f32).sqrt();
        let v0 = Vec3::new(0.0, 0.0, 0.0);
        let v1 = Vec3::new(1.0, dy, 0.0);
        let v2 = Vec3::new(1.0, dy, 1.0);
        let v3 = Vec3::new(0.0, 0.0, 1.0);
        let surface = BakeSurface {
            vertices: vec![v0, v1, v2, v3],
            // Upward-facing winding in glam's right-handed coordinate system;
            // the slope itself is steeper than max_slope so the spans should
            // still be rejected by the slope filter (not by the orientation
            // filter).
            indices: vec![0, 2, 1, 0, 3, 2],
            area_override: None,
        };
        let mut agent = AgentType::default();
        agent.max_slope = std::f32::consts::FRAC_PI_4; // 45 degrees
        let settings = default_settings_with_cs(0.5, 0.2);
        let (bmin, bmax) = compute_bounds(&[surface.clone()]).unwrap();
        let (hf, _chf) = voxelize(&[surface], &[], &agent, &settings, bmin, bmax);

        // No span should be walkable: every span came from a 60-degree
        // triangle.
        let any_walkable = hf.spans.iter().any(|col| col.iter().any(|s| s.walkable));
        assert!(!any_walkable, "expected no walkable spans above max_slope");
    }

    #[test]
    fn voxelize_low_ceiling_blocks_clearance() {
        let agent_height = 2.0;
        let floor = quad_surface(Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0), 0.0);
        // Ceiling 1.5m above floor; agent height 2.0m so clearance fails.
        let ceiling = quad_surface(Vec3::ZERO, Vec3::new(2.0, 0.0, 2.0), 1.5);
        let mut agent = AgentType::default();
        agent.height = agent_height;
        let settings = default_settings_with_cs(0.5, 0.2);
        let (bmin, bmax) = compute_bounds(&[floor.clone(), ceiling.clone()]).unwrap();
        let (hf, _chf) = voxelize(&[floor, ceiling], &[], &agent, &settings, bmin, bmax);

        // The floor span (bottom of column) should be marked non-walkable.
        let mut found_blocked = false;
        for col in &hf.spans {
            if col.is_empty() {
                continue;
            }
            let bottom = &col[0];
            if !bottom.walkable {
                found_blocked = true;
                break;
            }
        }
        assert!(found_blocked, "expected ground span blocked by low ceiling");
    }

    #[test]
    fn obstacle_carving_marks_spans_non_walkable() {
        // 4x4 floor quad with a 1x1 box obstacle in the center.
        let floor = quad_surface(Vec3::ZERO, Vec3::new(4.0, 0.0, 4.0), 0.0);
        let obstacle = BakeObstacle {
            shape: ObstacleShape::Box {
                half_extents: Vec3::new(0.5, 1.0, 0.5),
            },
            transform: (Vec3::new(2.0, 0.5, 2.0), Quat::IDENTITY),
        };
        let agent = AgentType::default();
        let settings = default_settings_with_cs(0.5, 0.2);
        let (bmin, bmax) = compute_bounds(&[floor.clone()]).unwrap();
        let (hf, _chf) = voxelize(&[floor], &[obstacle], &agent, &settings, bmin, bmax);

        // The center column should have its span non-walkable.
        let cx = ((2.0 - bmin.x) / settings.cell_size) as i32;
        let cz = ((2.0 - bmin.z) / settings.cell_size) as i32;
        let col_idx = hf.col_index(cx, cz);
        let center_walkable = hf.spans[col_idx].iter().any(|s| s.walkable);
        assert!(
            !center_walkable,
            "expected center column to be carved by obstacle"
        );
    }
}
