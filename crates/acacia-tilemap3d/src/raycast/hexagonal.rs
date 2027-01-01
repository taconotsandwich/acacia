//! The raycast walk over hexagonal prisms: from the prism holding the ray's
//! entry into a box around the cell bounds, across the face the ray leaves
//! each prism through, to the first occupied cell.

use acacia_core::Vector3Int;
use acacia_core::engine::{ToGlam, ToScript};
use glam::{IVec3, Vec3};

use super::CellHit;
use crate::tilemap::Tilemap3D;

/// One face of a cell's prism, relative to the cell centre: the cell holds
/// the points `p` with `normal . (p - centre) <= offset`, and the cell
/// across the face has its centre at `centre + toward`.
#[derive(Debug, Clone, Copy)]
struct Face {
    normal: Vec3,
    offset: f32,
    toward: Vec3,
}

/// The first occupied cell along the tilemap-local ray `origin + t *
/// direction` with `t` in `[0, max_distance]` on a hexagonal tilemap; `t`
/// is the hit distance.
pub(super) fn walk(tilemap: &Tilemap3D, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<CellHit> {
    if max_distance.is_nan() || max_distance < 0.0 || !origin.is_finite() || !direction.is_finite() {
        return None;
    }
    if direction == Vec3::ZERO {
        return None;
    }
    let cells = tilemap.cells();
    let bounds = cells.cell_bounds();
    if cells.used_cell_count() == 0 || bounds.is_empty() {
        return None;
    }
    let faces = faces(tilemap)?;
    let (low, high) = bounds_box(tilemap);
    let (mut t, end) = clip(origin, direction, low, high, max_distance)?;

    let mut cell = tilemap.local_to_tile((origin + direction * t).to_script());
    let mut around = neighbors(tilemap, cell.to_glam());
    let mut normal = IVec3::ZERO;
    let mut entered = None;
    if t > 0.0
        && let Some(face) = entry_face(&faces, origin - tilemap.tile_to_local(cell).to_glam(), direction)
    {
        normal = around[face] - cell.to_glam();
        entered = Some(face);
    }
    // Each step crosses into the next prism along the ray, and a line meets
    // a prism once; this many steps cover every prism the box holds on the
    // line, and stop a walk that float rounding stalls at a shared corner.
    let size = bounds.size().to_glam().as_i64vec3();
    let steps = 4 * (size.x + size.y + size.z) + 16;
    for _ in 0..steps {
        if bounds.contains(cell) {
            let value = cells.get_tile(cell);
            if !value.is_empty() {
                return Some(CellHit {
                    cell,
                    normal: normal.to_script(),
                    distance: t,
                    value,
                });
            }
        }
        // A ray leaves a convex prism through another face than the one it
        // came in by, so the walk never turns back to the cell it left.
        let (at, face) = exit_face(
            &faces,
            origin - tilemap.tile_to_local(cell).to_glam(),
            direction,
            entered,
        )?;
        if at > end {
            return None;
        }
        t = t.max(at);
        let next = around[face];
        around = neighbors(tilemap, next);
        entered = around.iter().position(|&back| back == cell.to_glam());
        normal = cell.to_glam() - next;
        cell = next.to_script();
    }
    None
}

/// A prism's faces: six sides, a top and a bottom.
const FACES: usize = 8;

/// The faces of every prism, in the order of [`Tilemap3D::neighbors`]: the
/// hexagon's sides, then the top and the bottom.
fn faces(tilemap: &Tilemap3D) -> Option<Vec<Face>> {
    let layout = tilemap.hexagons()?;
    let half_height = tilemap.cell_size().y * 0.5;
    // The tiling repeats by translation, so the cell across a face sits at
    // the same offset from every cell: cell zero's neighbours give it.
    let centre = tilemap.tile_to_local(Vector3Int::ZERO);
    let edges = layout.edges();
    let faces = edges
        .iter()
        .map(|(normal, offset)| (Vec3::new(normal.x, 0.0, -normal.y), offset))
        .chain([(Vec3::Y, half_height), (Vec3::NEG_Y, half_height)])
        .zip(neighbors(tilemap, IVec3::ZERO))
        .map(|((normal, offset), next)| Face {
            normal,
            offset,
            toward: (tilemap.tile_to_local(next.to_script()) - centre).to_glam(),
        })
        .collect();
    Some(faces)
}

/// The cells across the faces of `cell`, in face order.
fn neighbors(tilemap: &Tilemap3D, cell: IVec3) -> [IVec3; FACES] {
    let mut around = [cell; FACES];
    for (slot, next) in around.iter_mut().zip(tilemap.neighbors(cell.to_script())) {
        *slot = next.to_glam();
    }
    around
}

/// The face the ray leaves a prism through, `relative` being the ray origin
/// less the prism centre, and the `t` it leaves at; `entered` is the face it
/// came in by, which it cannot leave through.
fn exit_face(faces: &[Face], relative: Vec3, direction: Vec3, entered: Option<usize>) -> Option<(f32, usize)> {
    let mut exit: Option<(f32, usize)> = None;
    for (index, face) in faces.iter().enumerate() {
        let speed = face.normal.dot(direction);
        if speed <= 0.0 || entered == Some(index) {
            continue;
        }
        let at = (face.offset - face.normal.dot(relative)) / speed;
        if exit.is_none_or(|(best, kept)| {
            at < best || (at == best && nearer(faces, relative + direction * at, index, kept))
        }) {
            exit = Some((at, index));
        }
    }
    exit
}

/// The face the ray enters a prism through: the last one it crosses inward.
fn entry_face(faces: &[Face], relative: Vec3, direction: Vec3) -> Option<usize> {
    let mut entry: Option<(f32, usize)> = None;
    for (index, face) in faces.iter().enumerate() {
        let speed = face.normal.dot(direction);
        if speed >= 0.0 {
            continue;
        }
        let at = (face.offset - face.normal.dot(relative)) / speed;
        if entry.is_none_or(|(best, kept)| {
            at > best || (at == best && nearer(faces, relative + direction * at, index, kept))
        }) {
            entry = Some((at, index));
        }
    }
    entry.map(|(_, index)| index)
}

/// Whether `point`, crossing the plane faces `index` and `kept` share, lies
/// on the part of it that face `index` covers. Two sides share a plane when
/// the hexagon's side reaches the cell's size: that side of the brick
/// borders two cells, and the one whose centre lies nearer the point is
/// across the part the ray passes through.
fn nearer(faces: &[Face], point: Vec3, index: usize, kept: usize) -> bool {
    point.distance_squared(faces[index].toward) < point.distance_squared(faces[kept].toward)
}

/// A tilemap-local box holding every prism of the cell bounds.
fn bounds_box(tilemap: &Tilemap3D) -> (Vec3, Vec3) {
    let bounds = tilemap.cell_bounds();
    let (min, last) = (bounds.min(), bounds.max().to_glam() - IVec3::ONE);
    let size = tilemap.cell_size();
    // A line's centres shift by at most half a cell, so the extreme centres
    // lie on the first two and the last two lines of each axis.
    let ends = |low: i32, high: i32| {
        [
            low,
            low.saturating_add(1).min(high),
            high.saturating_sub(1).max(low),
            high,
        ]
    };
    let mut low = Vec3::INFINITY;
    let mut high = Vec3::NEG_INFINITY;
    for x in ends(min.x, last.x) {
        for z in ends(min.z, last.z) {
            let centre = tilemap.tile_to_local(Vector3Int::new(x, min.y, z));
            low = low.min(centre.to_glam());
            high = high.max(centre.to_glam());
        }
    }
    let half = size * 0.5;
    low -= half.to_glam();
    high += half.to_glam();
    low.y = min.y as f32 * size.y;
    high.y = (last.y as f32 + 1.0) * size.y;
    (low, high)
}

/// The part `[t, end]` of `[0, max_distance]` along the ray inside the box
/// `low..high`, or `None` when the ray misses it.
fn clip(origin: Vec3, direction: Vec3, low: Vec3, high: Vec3, max_distance: f32) -> Option<(f32, f32)> {
    let mut t = 0.0_f32;
    let mut end = max_distance;
    for axis in 0..3 {
        if direction[axis] == 0.0 {
            if origin[axis] < low[axis] || origin[axis] > high[axis] {
                return None;
            }
            continue;
        }
        let a = (low[axis] - origin[axis]) / direction[axis];
        let b = (high[axis] - origin[axis]) / direction[axis];
        t = t.max(a.min(b));
        end = end.min(a.max(b));
    }
    (t <= end).then_some((t, end))
}
