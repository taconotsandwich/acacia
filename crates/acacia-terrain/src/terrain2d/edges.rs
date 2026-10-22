//! Edge strips: runs of segments in one angle range, tiled with the
//! range's sprites, and the corner quads that end them.

use acacia_core::AssetId;
use glam::Vec2;

use super::corners::{contains, exit_parameter, PlacedCorner};
use super::mesh::{
    mitre, outer_normal, travel_direction, FlatOutline, FrameLookup, ShapeEdgeBatch, ShapeVertex,
    SpriteFrame,
};
use super::profile::ShapeProfile;

/// Consecutive segments in one angle range, between two breaks.
#[derive(Debug, Clone, Copy)]
struct Run {
    first: usize,
    count: usize,
    range: usize,
    /// The run is the whole closed outline, with no break anywhere.
    cyclic: bool,
}

/// A run's flattened polyline with the values each vertex carries.
#[derive(Debug, Default)]
struct RunLine {
    positions: Vec<Vec2>,
    heights: Vec<f32>,
    /// Unit outer normals, mitred at joints.
    normals: Vec<Vec2>,
    /// The shape segment the sub-segment starting at each vertex belongs to.
    segments: Vec<usize>,
}

impl RunLine {
    /// The position, joint normal and height at arc length `s` on the
    /// sub-segment starting at vertex `sub`. Interpolating the offset edges
    /// preserves the same strip boundary when a sprite copy splits a side.
    fn at(&self, arc: &[f32], sub: usize, s: f32) -> (Vec2, Vec2, f32) {
        let (a, b) = (sub, sub + 1);
        let span = arc[b] - arc[a];
        let t = if span > 0.0 {
            ((s - arc[a]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if t <= 0.0 {
            return (self.positions[a], self.normals[a], self.heights[a]);
        }
        if t >= 1.0 {
            return (self.positions[b], self.normals[b], self.heights[b]);
        }
        let height = self.heights[a] + (self.heights[b] - self.heights[a]) * t;
        let offset = (self.normals[a] * self.heights[a]).lerp(self.normals[b] * self.heights[b], t);
        let normal = if height > 0.0 {
            offset / height
        } else {
            self.normals[a].lerp(self.normals[b], t)
        };
        (self.positions[a].lerp(self.positions[b], t), normal, height)
    }
}

/// The edge batches of the outline in draw order: the edge runs grouped by
/// (order, atlas) and sorted by order, then one batch of corner quads per
/// atlas.
pub(super) fn build_edges(
    outline: &FlatOutline,
    corners: &[Option<PlacedCorner>],
    profile: &ShapeProfile,
    stretch: bool,
    frame: &FrameLookup<'_>,
) -> Vec<ShapeEdgeBatch> {
    let mut batches: Vec<ShapeEdgeBatch> = Vec::new();
    for run in runs(outline, corners) {
        let range = &profile.angle_ranges[run.range];
        if range.sprites.is_empty() {
            continue;
        }
        let line = run_line(outline, corners, run);
        let variant_frame = |segment: usize| {
            let variant = i64::from(outline.segments[segment].sprite_variant)
                .rem_euclid(range.sprites.len() as i64) as usize;
            frame(&range.sprites[variant])
        };
        tile_run(
            &line,
            outline.closed,
            stretch,
            &variant_frame,
            |frame, vertices, indices| {
                batch_for(&mut batches, range.order, frame.atlas, frame.normal_map)
                    .append(vertices, indices);
            },
        );
    }
    batches.sort_by_key(|batch| batch.order);

    let corner_order = batches.last().map_or(0, |batch| batch.order);
    let edge_count = batches.len();
    for corner in corners.iter().flatten() {
        let batch = match batches[edge_count..].iter().position(|batch| {
            batch.atlas == corner.frame.atlas && batch.normal_map == corner.frame.normal_map
        }) {
            Some(index) => &mut batches[edge_count + index],
            None => {
                batches.push(empty_batch(
                    corner_order,
                    corner.frame.atlas,
                    corner.frame.normal_map,
                ));
                batches.last_mut().expect("just pushed")
            }
        };
        let (vertices, indices) = corner_quad(corner);
        batch.append(vertices, indices);
    }
    batches
}

/// The runs of the outline. A run breaks where the angle range changes and
/// at a placed corner; segments in no range belong to no run.
fn runs(outline: &FlatOutline, corners: &[Option<PlacedCorner>]) -> Vec<Run> {
    let segments = &outline.segments;
    let n = segments.len();
    // Whether a run must start at the start of `segment`.
    let breaks = |segment: usize| match outline.previous(segment) {
        None => true,
        Some(previous) => {
            corners[segment].is_some() || segments[previous].range != segments[segment].range
        }
    };
    let Some(start) = (0..n).find(|&segment| breaks(segment)) else {
        // A closed outline in a single range with no corner: one cyclic run.
        return segments[0]
            .range
            .map(|range| Run {
                first: 0,
                count: n,
                range,
                cyclic: true,
            })
            .into_iter()
            .collect();
    };
    let mut runs: Vec<Run> = Vec::new();
    for offset in 0..n {
        let segment = (start + offset) % n;
        let Some(range) = segments[segment].range else {
            continue;
        };
        match runs.last_mut() {
            Some(run) if !breaks(segment) && (run.first + run.count) % n == segment => {
                run.count += 1;
            }
            _ => runs.push(Run {
                first: segment,
                count: 1,
                range,
                cyclic: false,
            }),
        }
    }
    runs
}

/// The run's polyline, with joint normals and the corner trims applied.
fn run_line(outline: &FlatOutline, corners: &[Option<PlacedCorner>], run: Run) -> RunLine {
    let n = outline.segments.len();
    let closed = outline.closed;
    let mut line = RunLine::default();
    for offset in 0..run.count {
        let segment = (run.first + offset) % n;
        let flat = &outline.segments[segment];
        let skip = usize::from(offset > 0);
        // The joint vertex starts this segment's first sub-segment.
        if let Some(joint) = line.segments.last_mut() {
            *joint = segment;
        }
        line.positions.extend(&flat.samples[skip..]);
        line.heights.extend(&flat.heights[skip..]);
        line.segments
            .extend(std::iter::repeat_n(segment, flat.samples.len() - skip));
    }
    let count = line.positions.len();
    if count < 2 {
        return RunLine::default();
    }
    let side = |positions: &[Vec2], i: usize| outer_normal(positions[i + 1] - positions[i], closed);
    line.normals = (0..count)
        .map(|i| match i {
            0 => side(&line.positions, 0),
            i if i == count - 1 => side(&line.positions, count - 2),
            i => mitre(side(&line.positions, i - 1), side(&line.positions, i)),
        })
        .collect();

    // The ends: mitred into the neighbouring run, or cut by a corner.
    let last_segment = (run.first + run.count - 1) % n;
    let start_point = run.first;
    let end_point = outline.end_point(last_segment);
    // A neighbouring segment in another range, seen from the run: its
    // side normal where it touches the run.
    let neighbour_side = |segment: Option<usize>, before: bool| {
        let flat = &outline.segments[segment?];
        let direction = if before {
            flat.last_direction()
        } else {
            flat.first_direction()
        };
        flat.range.and(direction).map(|d| outer_normal(d, closed))
    };
    if run.cyclic {
        let joint = mitre(line.normals[count - 1], line.normals[0]);
        line.normals[0] = joint;
        line.normals[count - 1] = joint;
        return line;
    }
    if corners[start_point].is_none() {
        if let Some(previous) = neighbour_side(outline.previous(run.first), true) {
            line.normals[0] = mitre(previous, line.normals[0]);
        }
    }
    if corners[end_point].is_none() {
        if let Some(next) = neighbour_side(outline.next(last_segment), false) {
            line.normals[count - 1] = mitre(line.normals[count - 1], next);
        }
    }
    if let Some(corner) = &corners[start_point] {
        trim_start(&mut line, corner, closed);
    }
    if let Some(corner) = &corners[end_point] {
        trim_end(&mut line, corner, closed);
    }
    line
}

/// Cuts the line's start back to where it leaves the corner's quad.
fn trim_start(line: &mut RunLine, corner: &PlacedCorner, closed: bool) {
    if line.positions.is_empty() || !contains(corner.quad, line.positions[0]) {
        return;
    }
    for i in 0..line.positions.len() - 1 {
        let (a, b) = (line.positions[i], line.positions[i + 1]);
        let Some(t) = exit_parameter(a, b, corner.quad) else {
            continue;
        };
        let height = line.heights[i] + (line.heights[i + 1] - line.heights[i]) * t;
        let segment = line.segments[i];
        line.positions.splice(0..=i, [a.lerp(b, t)]);
        line.heights.splice(0..=i, [height]);
        line.normals.splice(0..=i, [outer_normal(b - a, closed)]);
        line.segments.splice(0..=i, [segment]);
        return;
    }
    *line = RunLine::default();
}

/// Cuts the line's end back to where it enters the corner's quad.
fn trim_end(line: &mut RunLine, corner: &PlacedCorner, closed: bool) {
    let count = line.positions.len();
    if count == 0 || !contains(corner.quad, line.positions[count - 1]) {
        return;
    }
    for i in (1..count).rev() {
        let (a, b) = (line.positions[i], line.positions[i - 1]);
        let Some(t) = exit_parameter(a, b, corner.quad) else {
            continue;
        };
        let height = line.heights[i] + (line.heights[i - 1] - line.heights[i]) * t;
        let segment = line.segments[i - 1];
        line.positions.splice(i.., [a.lerp(b, t)]);
        line.heights.splice(i.., [height]);
        line.normals.splice(i.., [outer_normal(a - b, closed)]);
        line.segments.splice(i.., [segment]);
        return;
    }
    *line = RunLine::default();
}

/// Tiles the line with sprite copies and hands each copy's geometry to
/// `emit`. `count = max(1, round(L / w))` copies of the first copy's sprite
/// width `w` are stretched to `L / count`; with `stretch` there is one copy.
/// Each copy draws the sprite variant of the segment it starts on.
fn tile_run(
    line: &RunLine,
    closed: bool,
    stretch: bool,
    variant_frame: &dyn Fn(usize) -> Option<SpriteFrame>,
    mut emit: impl FnMut(&SpriteFrame, Vec<ShapeVertex>, Vec<u32>),
) {
    let mut arc = Vec::with_capacity(line.positions.len());
    let mut total = 0.0;
    for (i, &position) in line.positions.iter().enumerate() {
        if i > 0 {
            total += position.distance(line.positions[i - 1]);
        }
        arc.push(total);
    }
    if line.positions.len() < 2 || total <= f32::EPSILON {
        return;
    }
    let Some(first) = variant_frame(line.segments[0]) else {
        return;
    };
    let count = if stretch {
        1
    } else {
        ((total / first.size.x).round() as usize).max(1)
    };
    let length = total / count as f32;

    let mut sub = 0;
    for copy in 0..count {
        let s0 = length * copy as f32;
        let s1 = if copy + 1 == count {
            total
        } else {
            length * (copy + 1) as f32
        };
        while sub + 2 < arc.len() && arc[sub + 1] <= s0 {
            sub += 1;
        }
        let Some(frame) = variant_frame(line.segments[sub]) else {
            continue;
        };
        let mut columns = vec![s0];
        columns.extend(arc.iter().copied().filter(|&s| s0 < s && s < s1));
        columns.push(s1);

        let rect = frame.rect;
        let thickness = frame.size.y;
        let mut vertices = Vec::with_capacity(columns.len() * 2);
        let mut cursor = sub;
        for &s in &columns {
            while cursor + 2 < arc.len() && arc[cursor + 1] < s {
                cursor += 1;
            }
            let (position, normal, height) = line.at(&arc, cursor, s);
            let extent = normal * height * thickness;
            let tangent = travel_direction(normal.normalize_or_zero(), closed);
            let u = rect.min.x + (s - s0) / (s1 - s0) * rect.width();
            vertices.push(ShapeVertex {
                position: position + extent * (1.0 - frame.pivot.y),
                uv: Vec2::new(u, rect.min.y),
                tangent,
                bitangent: normal.normalize_or_zero(),
            });
            vertices.push(ShapeVertex {
                position: position - extent * frame.pivot.y,
                uv: Vec2::new(u, rect.max.y),
                tangent,
                bitangent: normal.normalize_or_zero(),
            });
        }
        emit(&frame, vertices, strip_indices(columns.len(), closed));
    }
}

/// Two triangles per pair of columns, counterclockwise. Each column is an
/// (outer, inner) vertex pair; the outer side is on the right of travel on a
/// closed outline and on the left on an open one.
fn strip_indices(columns: usize, closed: bool) -> Vec<u32> {
    let mut indices = Vec::with_capacity((columns - 1) * 6);
    for column in 0..columns as u32 - 1 {
        let (outer0, inner0) = (column * 2, column * 2 + 1);
        let (outer1, inner1) = (outer0 + 2, inner0 + 2);
        let (left0, right0, left1, right1) = if closed {
            (inner0, outer0, inner1, outer1)
        } else {
            (outer0, inner0, outer1, inner1)
        };
        indices.extend([left0, right0, right1, left0, right1, left1]);
    }
    indices
}

/// The corner's quad: texel `+y` runs down, so the quad's top takes the
/// rect's first row.
fn corner_quad(corner: &PlacedCorner) -> (Vec<ShapeVertex>, Vec<u32>) {
    let (q, r) = (corner.quad, corner.frame.rect);
    let vertex = |x: f32, y: f32, u: f32, v: f32| ShapeVertex {
        position: Vec2::new(x, y),
        uv: Vec2::new(u, v),
        tangent: Vec2::X,
        bitangent: Vec2::Y,
    };
    let vertices = vec![
        vertex(q.min.x, q.min.y, r.min.x, r.max.y),
        vertex(q.max.x, q.min.y, r.max.x, r.max.y),
        vertex(q.max.x, q.max.y, r.max.x, r.min.y),
        vertex(q.min.x, q.max.y, r.min.x, r.min.y),
    ];
    (vertices, vec![0, 1, 2, 0, 2, 3])
}

fn empty_batch(order: i32, atlas: AssetId, normal_map: Option<AssetId>) -> ShapeEdgeBatch {
    ShapeEdgeBatch {
        order,
        atlas,
        normal_map,
        vertices: Vec::new(),
        indices: Vec::new(),
    }
}

/// The batch for (order, atlas), created at the end when missing.
fn batch_for(
    batches: &mut Vec<ShapeEdgeBatch>,
    order: i32,
    atlas: AssetId,
    normal_map: Option<AssetId>,
) -> &mut ShapeEdgeBatch {
    match batches.iter().position(|batch| {
        batch.order == order && batch.atlas == atlas && batch.normal_map == normal_map
    }) {
        Some(index) => &mut batches[index],
        None => {
            batches.push(empty_batch(order, atlas, normal_map));
            batches.last_mut().expect("just pushed")
        }
    }
}

impl ShapeEdgeBatch {
    /// Appends geometry whose indices count from its own first vertex.
    fn append(&mut self, vertices: Vec<ShapeVertex>, indices: Vec<u32>) {
        let base = self.vertices.len() as u32;
        self.vertices.extend(vertices);
        self.indices
            .extend(indices.into_iter().map(|index| base + index));
    }
}
