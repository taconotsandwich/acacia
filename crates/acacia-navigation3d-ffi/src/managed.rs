use std::mem::MaybeUninit;

use crate::status::TRUNCATED;
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::abi::Out;
use glam::Vec3;

/// FFI-safe navmesh hit result. Mirrors `acacia_navigation3d::NavMeshHit3D` but
/// uses primitive-only fields so the C# side can `Marshal.PtrToStructure` it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshHit3D {
    pub position: FfiVec3,
    pub normal: FfiVec3,
    pub distance: f32,
    pub polygon_index: u32,
    pub area: u32,
}

/// Status code returned by acacia_nav3d_find_path / try_take when the path
/// buffer is too small to hold the entire path. The returned value is the
/// number of waypoints actually written; the out_count slot is filled with
/// the requested total length so the caller can grow and retry.
pub(crate) fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Copy what fits of `path` into `out_waypoints` and record its totals.
///
/// Returns the point count, or `TRUNCATED` when the path has more points than
/// `capacity`. A null buffer arrives as an empty `out_waypoints`: it receives
/// nothing and the result is still measured against `capacity`. `out_count`
/// receives the full point count either way, so the caller can grow the buffer
/// and retry.
pub(crate) fn write_path_into_buffer(
    path: &acacia_navigation3d::NavPath3D,
    out_waypoints: &mut [MaybeUninit<FfiVec3>],
    capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    let waypoints = path.waypoints();
    for (slot, &point) in out_waypoints.iter_mut().zip(waypoints) {
        slot.write(FfiVec3::from(point));
    }
    out_count.write(waypoints.len() as u32);
    out_is_complete.write(path.is_complete() as u8);
    out_total_length.write(path.total_length());
    if waypoints.len() > capacity as usize {
        TRUNCATED
    } else {
        waypoints.len() as i32
    }
}
