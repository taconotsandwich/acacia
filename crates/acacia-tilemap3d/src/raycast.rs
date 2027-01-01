//! Tilemap3D raycasts. Square cells take an Amanatides-Woo walk over the
//! cells, clipped to the cell bounds, that steps cell by cell only inside
//! chunks holding a tile and jumps over every other chunk in one step.
//! Hexagonal prisms take a walk from prism to prism across the face the ray
//! leaves through, clipped to a box around the cell bounds.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Vector3, Vector3Int};
use acacia_ecs::transform3d::WorldTransform3D;
use glam::{IVec3, Vec3};

use super::cells::{CHUNK_SIZE, TileCell3D, TileData3D, chunk_key, local_index};
use super::coordinates::world_from_local;
use super::tilemap::Tilemap3D;

mod hexagonal;

/// The first occupied cell along a ray.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct CellHit {
    /// The cell the ray hit.
    pub cell: Vector3Int,
    /// The step in cell coordinates from the hit cell to the cell the ray
    /// came from, across the face it entered through: on square cells that
    /// face's outward normal, one axis at -1 or 1. Zero when the ray starts
    /// inside the cell.
    pub normal: Vector3Int,
    /// How far along the ray the cell starts, in the units of the ray.
    pub distance: f32,
    /// The tile in the hit cell.
    pub value: TileCell3D,
}

impl TileData3D {
    /// The first occupied cell along the tilemap-local ray from `origin`
    /// towards `direction`, for cells of `cell_size`, no further than
    /// `max_distance` local units.
    ///
    /// `None` when the ray hits no cell within reach, when `direction` is
    /// zero or not finite, or when a `cell_size` component is not a positive
    /// finite number.
    pub fn raycast(
        &self,
        origin: Vector3,
        direction: Vector3,
        cell_size: Vector3,
        max_distance: f32,
    ) -> Option<CellHit> {
        if !(cell_size.is_finite() && cell_size.to_glam().cmpgt(Vec3::ZERO).all()) {
            return None;
        }
        let direction = direction.to_glam().try_normalize()?;
        walk(
            self,
            (origin / cell_size).to_glam(),
            direction / cell_size.to_glam(),
            max_distance,
        )
    }
}

impl Tilemap3D {
    /// The first occupied cell along the world ray from `origin` towards
    /// `direction`, no further than `max_distance` world units, under the
    /// tilemap's world transform. The hit distance is in world units too.
    ///
    /// `None` when the ray hits no cell within reach, when `direction` is
    /// zero or not finite, or when the transform has no inverse.
    pub(crate) fn raycast_world(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        transform: &WorldTransform3D,
    ) -> Option<CellHit> {
        let direction = direction.try_normalize()?;
        let world = world_from_local(transform);
        if world.matrix3.determinant() == 0.0 {
            return None;
        }
        // The inverse keeps the ray parameter: a local point at `t` is the
        // world point at `t`, so the walk measures world distance.
        let local = world.inverse();
        if self.hexagons().is_some() {
            return hexagonal::walk(
                self,
                local.transform_point3(origin),
                local.transform_vector3(direction),
                max_distance,
            );
        }
        let cell_size = self.cell_size();
        walk(
            self.cells(),
            local.transform_point3(origin) / cell_size.to_glam(),
            local.transform_vector3(direction) / cell_size.to_glam(),
            max_distance,
        )
    }
}

/// The walk over unit cells: the ray is `origin + t * direction` in cell
/// coordinates, and `t` is reported as the hit distance.
fn walk(data: &TileData3D, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<CellHit> {
    if max_distance.is_nan() || max_distance < 0.0 || !origin.is_finite() || !direction.is_finite() {
        return None;
    }
    let bounds = data.cell_bounds();
    if data.used_cell_count() == 0 || bounds.is_empty() {
        return None;
    }
    let (min, max) = (bounds.min().to_glam(), bounds.max().to_glam());
    let step = IVec3::from_array(direction.to_array().map(|d| (d > 0.0) as i32 - (d < 0.0) as i32));
    if step == IVec3::ZERO {
        return None;
    }

    // Clip the ray to the bounds: no cell outside them holds a tile.
    let mut t = 0.0_f32;
    let mut end = max_distance;
    let mut entry_axis = None;
    for axis in 0..3 {
        let (low, high) = (min[axis] as f32, max[axis] as f32);
        if step[axis] == 0 {
            if origin[axis] < low || origin[axis] >= high {
                return None;
            }
            continue;
        }
        let (near, far) = if step[axis] > 0 { (low, high) } else { (high, low) };
        let t_near = (near - origin[axis]) / direction[axis];
        let t_far = (far - origin[axis]) / direction[axis];
        if t_near > t {
            t = t_near;
            entry_axis = Some(axis);
        }
        end = end.min(t_far);
    }
    if t > end {
        return None;
    }

    let last = max - IVec3::ONE;
    let mut cell = (origin + direction * t).floor().as_ivec3().clamp(min, last);
    let mut normal = IVec3::ZERO;
    if let Some(axis) = entry_axis {
        cell[axis] = if step[axis] > 0 { min[axis] } else { last[axis] };
        normal[axis] = -step[axis];
    }
    let delta = direction.abs().recip();
    let mut next = crossings(origin, direction, step, cell);

    while t <= end && bounds.contains(cell.to_script()) {
        let key = chunk_key(cell);
        match data.chunk_by_key(key).filter(|chunk| !chunk.is_empty()) {
            Some(chunk) => {
                let value = chunk.get(local_index(cell));
                if !value.is_empty() {
                    return Some(CellHit {
                        cell: cell.to_script(),
                        normal: normal.to_script(),
                        distance: t,
                        value,
                    });
                }
                let axis = nearest(next);
                t = next[axis];
                cell[axis] = cell[axis].checked_add(step[axis])?;
                next[axis] += delta[axis];
                normal = IVec3::ZERO;
                normal[axis] = -step[axis];
            }
            None => {
                // Leave the empty chunk through the face the ray meets first
                // and land in the cell just past it.
                let low = key * CHUNK_SIZE;
                let high = low + IVec3::splat(CHUNK_SIZE - 1);
                let far_cell = IVec3::select(step.cmpgt(IVec3::ZERO), high, low);
                let exits = crossings(origin, direction, step, far_cell);
                let axis = nearest(exits);
                t = exits[axis];
                cell = (origin + direction * t).floor().as_ivec3().clamp(low, high);
                cell[axis] = far_cell[axis].checked_add(step[axis])?;
                normal = IVec3::ZERO;
                normal[axis] = -step[axis];
                next = crossings(origin, direction, step, cell);
            }
        }
    }
    None
}

/// The `t` at which the ray leaves `cell` across each axis; infinite on an
/// axis the ray does not move along.
fn crossings(origin: Vec3, direction: Vec3, step: IVec3, cell: IVec3) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|axis| match step[axis] {
        0 => f32::INFINITY,
        s => {
            let boundary = if s > 0 {
                cell[axis] as f32 + 1.0
            } else {
                cell[axis] as f32
            };
            (boundary - origin[axis]) / direction[axis]
        }
    }))
}

/// The axis with the smallest crossing, the first on a tie.
fn nearest(crossings: Vec3) -> usize {
    if crossings.x <= crossings.y && crossings.x <= crossings.z {
        0
    } else if crossings.y <= crossings.z {
        1
    } else {
        2
    }
}
