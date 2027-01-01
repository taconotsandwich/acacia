use super::surface::terrain_surface;
use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec3;

/// Try to sample the terrain height at a world-space `(x, z)`
/// position, writing the result to `out_height` on success.
///
/// Returns:
/// - `Ok` when a finite height was written.
/// - `InvalidArgument` when the query has no terrain height
///   (out-of-bounds, hole vertex, unloaded tile/data, invalid
///   coordinates, or null out pointer).
/// - `EntityDead` when the entity is dead.
/// - `ComponentNotFound` when the entity has no `Terrain3D` component.
/// - `InternalError` when no world pointer is installed.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_try_sample_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_height: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_height.is_null() {
            return report("out_height", ArgError::Null { len: None });
        }
        if !world_x.is_finite() || !world_z.is_finite() {
            set_last_error("terrain sample position must be finite");
            return StatusCode::InvalidArgument;
        }

        with_world(|world| {
            let surface = match terrain_surface(world, acacia_core::Entity::from(entity)) {
                Ok(surface) => surface,
                Err(status) => return status,
            };
            let Some(height) = surface.height(Vec3::new(world_x, 0.0, world_z)) else {
                set_last_error("terrain height is unavailable at the requested position");
                return StatusCode::InvalidArgument;
            };
            out_height.write(height);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Returns `1` if the world-space `(x, z)` position falls on a
/// terrain hole, `0` if the position is solid terrain, `2` off the
/// terrain and where its data or tile has not loaded, and `-1` on an
/// error (entity dead, no `Terrain3D`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_is_hole(entity: FfiEntity, world_x: f32, world_z: f32) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let surface = match terrain_surface(world, acacia_core::Entity::from(entity)) {
                Ok(surface) => surface,
                Err(StatusCode::InvalidArgument) => return 2,
                Err(_) => return -1,
            };
            let probe = surface.is_hole(Vec3::new(world_x, 0.0, world_z));
            match probe {
                Some(true) => 1,
                Some(false) => 0,
                None => 2,
            }
        })
        .unwrap_or(-1)
    })
}

/// Sample the terrain surface normal at a world-space `(x, z)`
/// position, writing the three components into the provided out-
/// pointers. Returns [`StatusCode::Ok`] on success and a non-`Ok`
/// status when there is no terrain height at the requested position.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_sample_normal(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_nx: Out<'_, f32>,
    out_ny: Out<'_, f32>,
    out_nz: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_nx.is_null() {
            return report("out_nx", ArgError::Null { len: None });
        }
        if out_ny.is_null() {
            return report("out_ny", ArgError::Null { len: None });
        }
        if out_nz.is_null() {
            return report("out_nz", ArgError::Null { len: None });
        }
        if !world_x.is_finite() || !world_z.is_finite() {
            set_last_error("terrain normal position must be finite");
            return StatusCode::InvalidArgument;
        }
        with_world(|world| {
            let surface = match terrain_surface(world, acacia_core::Entity::from(entity)) {
                Ok(surface) => surface,
                Err(status) => return status,
            };
            let Some(normal) = surface.normal(Vec3::new(world_x, 0.0, world_z)) else {
                set_last_error("terrain normal is unavailable at the requested position");
                return StatusCode::InvalidArgument;
            };
            out_nx.write(normal.x);
            out_ny.write(normal.y);
            out_nz.write(normal.z);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Sample the per-layer splatmap weights at a world `(x, z)`
/// position. Writes up to `min(max_weights, layer_count)` floats
/// into `out_weights`. Returns the number of weights actually
/// written, or `-1` on error.
///
/// Pass `max_weights == 0` with a null `out_weights` pointer to
/// probe the terrain's layer count without copying anything.
///
/// # Safety
///
/// `out_weights` must point to at least `max_weights` writable
/// `f32` slots when `max_weights > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain3d_sample_splat(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_weights: *mut f32,
    max_weights: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_weights` writable for `max_weights` floats, or
        // null with a zero `max_weights` to probe the layer count.
        let out_weights = match unsafe { out_slice(out_weights, max_weights) } {
            Ok(out_weights) => out_weights,
            Err(err) => {
                report("out_weights", err);
                return -1;
            }
        };
        if !world_x.is_finite() || !world_z.is_finite() {
            set_last_error("terrain splat position must be finite");
            return -1;
        }
        let weights = with_world(|world| {
            let surface = terrain_surface(world, acacia_core::Entity::from(entity)).ok()?;
            let weights = surface.splat(Vec3::new(world_x, 0.0, world_z));
            if weights.is_none() {
                set_last_error("terrain splat is unavailable at the requested position");
            }
            weights
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            None
        });
        let Some(weights) = weights else {
            return -1;
        };
        if out_weights.is_empty() {
            return weights.len() as i32;
        }
        copy_truncating(out_weights, &weights).written as i32
    })
}
