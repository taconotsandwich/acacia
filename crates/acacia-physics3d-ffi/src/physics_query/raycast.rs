use acacia_physics3d::PhysicsWorld3D;
use acacia_scripting_core::abi::{ArgError, Out, out_slice, write_iter};
use acacia_scripting_core::{FfiBool, FfiVec3, report};

use acacia_scripting_core::ffi::validation::{require_finite_vec3, require_non_negative, require_non_zero_vec3};
use glam::Vec3;

use crate::ffi_types::{FfiPhysicsQueryFfi, FfiRaycastHitFfi};

use super::{physics_query_filter, validate_query};

/// Cast a ray and return the closest hit.
///
/// Returns `FfiBool::TRUE` if a hit was found and `out_hit` was written.
/// A null `out_hit` is refused with `FfiBool::FALSE`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics3d_raycast(
    origin: FfiVec3,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_hit: Out<'_, FfiRaycastHitFfi>,
) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        if out_hit.is_null() {
            report("out_hit", ArgError::Null { len: None });
            return FfiBool::FALSE;
        }

        let origin = match require_finite_vec3(Vec3::from(origin), "ray origin") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let direction = match require_non_zero_vec3(Vec3::from(direction), "ray direction") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        let max_dist = match require_non_negative(max_dist, "max distance") {
            Ok(value) => value,
            Err(_) => return FfiBool::FALSE,
        };
        if validate_query(query).is_err() {
            return FfiBool::FALSE;
        }

        let result = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()?
                .raycast(origin, direction, max_dist, query)
        });

        if let Some(Some(hit)) = result {
            out_hit.write(hit.into());
            FfiBool::TRUE
        } else {
            FfiBool::FALSE
        }
    })
}

/// Cast a ray and collect all hits into the caller-provided buffer.
///
/// Returns the number of hits written (capped at `buf_len`). If `out_buf` is
/// null or `buf_len` <= 0, returns 0.
///
/// # Safety
///
/// Unless `buf_len` is zero or negative, `out_buf` must point to `buf_len`
/// writable `FfiRaycastHitFfi` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics3d_raycast_all(
    origin: FfiVec3,
    direction: FfiVec3,
    max_dist: f32,
    query: FfiPhysicsQueryFfi,
    out_buf: *mut FfiRaycastHitFfi,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let origin = match require_finite_vec3(Vec3::from(origin), "ray origin") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        let direction = match require_non_zero_vec3(Vec3::from(direction), "ray direction") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        let max_dist = match require_non_negative(max_dist, "max distance") {
            Ok(value) => value,
            Err(_) => return 0,
        };
        if validate_query(query).is_err() {
            return 0;
        }

        // SAFETY: C# passes `out_buf` as `buf_len` writable hits.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }

        let hits = super::with_world(|world| {
            let query = match physics_query_filter(world, query) {
                Ok(value) => value,
                Err(_) => return None,
            };
            world
                .get_resource::<PhysicsWorld3D>()
                .map(|pw| pw.raycast_all(origin, direction, max_dist, query))
        });

        match hits {
            Some(Some(hits)) => write_iter(out, hits.into_iter().map(FfiRaycastHitFfi::from)) as i32,
            _ => 0,
        }
    })
}
