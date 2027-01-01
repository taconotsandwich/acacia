//! Generation-checked, world-scoped prepared zone geometry handles across FFI.

#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
use acacia_core::engine::{ToScript, script_slice};
use acacia_ecs::Resource;
use acacia_ffi_abi::HandleTable;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ffi_abi::{ArgError, Out, slice};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::ffi::access::{read_world, write_world};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::report;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::{FfiQuat, FfiZoneBounds3D, FfiZoneProjection3D, FfiZoneShape3D};
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::{FfiZoneBounds2D, FfiZoneProjection2D, FfiZoneShape2D};
#[cfg(feature = "dimension-2d")]
use acacia_zone::ZoneGeometry2D;
#[cfg(feature = "dimension-3d")]
use acacia_zone::ZoneGeometry3D;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::zone_error;
#[cfg(feature = "dimension-2d")]
use super::zone2d::decode_shape_2d;
#[cfg(feature = "dimension-3d")]
use super::zone3d::decode_shape_3d;

#[derive(Default)]
struct ZoneGeometryHost {
    #[cfg(feature = "dimension-2d")]
    geom_2d: HandleTable<ZoneGeometry2D>,
    #[cfg(feature = "dimension-3d")]
    geom_3d: HandleTable<ZoneGeometry3D>,
}

impl Resource for ZoneGeometryHost {}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn with_host_write<T>(f: impl FnOnce(&mut ZoneGeometryHost) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    write_world(|world| {
        if world.get_resource::<ZoneGeometryHost>().is_none() {
            world.insert_resource(ZoneGeometryHost::default());
        }
        let mut host = world
            .get_resource_mut::<ZoneGeometryHost>()
            .expect("geometry host just inserted");
        f(&mut host)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn with_host_read<T>(f: impl FnOnce(&ZoneGeometryHost) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    read_world(|world| {
        let Some(host) = world.get_resource::<ZoneGeometryHost>() else {
            set_last_error("StaleHandle: zone geometry handle is not live");
            return Err(StatusCode::InvalidHandle);
        };
        f(&host)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn lookup_geometry<G>(table: &HandleTable<G>, handle: u64) -> Result<&G, StatusCode> {
    if handle == 0 {
        set_last_error("null zone geometry handle");
        return Err(StatusCode::InvalidArgument);
    }
    table.get(handle).ok_or_else(|| {
        set_last_error("StaleHandle: zone geometry handle is not live");
        StatusCode::InvalidHandle
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn remove_geometry<G>(table: &mut HandleTable<G>, handle: u64) -> StatusCode {
    if handle == 0 {
        set_last_error("null zone geometry handle");
        return StatusCode::InvalidArgument;
    }
    if table.remove(handle).is_some() {
        StatusCode::Ok
    } else {
        set_last_error("StaleHandle: zone geometry handle is not live");
        StatusCode::InvalidHandle
    }
}

/// Prepare a 2D zone shape under the given placement into a reusable native handle.
///
/// # Safety
/// `points` must be valid for `point_count` readable `Vec2` elements when non-zero.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_geometry2d_prepare(
    shape: FfiZoneShape2D,
    size: Vec2,
    radius: f32,
    half_height: f32,
    points: *const Vec2,
    point_count: u32,
    translation: Vec2,
    rotation: f32,
    scale: Vec2,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        // SAFETY: caller supplies `point_count` readable Vec2 elements when point_count > 0.
        let point_slice = match unsafe { slice::<Vec2>(points, point_count) } {
            Ok(slice) => slice,
            Err(err) => return report("points", err),
        };
        let parsed_shape =
            match decode_shape_2d(shape, size.to_script(), radius, half_height, script_slice(point_slice)) {
                Ok(shape) => shape,
                Err(status) => return status,
            };
        let geometry = match ZoneGeometry2D::prepare(&parsed_shape, translation, rotation, scale) {
            Ok(geometry) => geometry,
            Err(err) => return zone_error(err),
        };
        match with_host_write(|host| {
            host.geom_2d.insert(geometry).ok_or_else(|| {
                set_last_error("zone geometry handle table is full");
                StatusCode::PoolFull
            })
        }) {
            Ok(handle) => {
                out.write(handle);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Project a 2D point against a prepared 2D zone geometry handle.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_geometry2d_project(
    geometry: u64,
    point: Vec2,
    out: Out<'_, FfiZoneProjection2D>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        if !point.is_finite() {
            set_last_error("projection point must be finite");
            return StatusCode::InvalidArgument;
        }
        match with_host_read(|host| {
            let prepared = lookup_geometry(&host.geom_2d, geometry)?;
            Ok(prepared.project(point))
        }) {
            Ok(proj) => {
                out.write(FfiZoneProjection2D {
                    point: proj.point.to_script(),
                    distance: proj.distance,
                    inside: u8::from(proj.inside),
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Query the finite world-space bounds of a prepared 2D zone geometry handle.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_geometry2d_bounds(
    geometry: u64,
    out_has_bounds: Out<'_, u8>,
    out_bounds: Out<'_, FfiZoneBounds2D>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_bounds.is_null() {
            return report("out_has_bounds", ArgError::Null { len: None });
        }
        if out_bounds.is_null() {
            return report("out_bounds", ArgError::Null { len: None });
        }
        match with_host_read(|host| {
            let prepared = lookup_geometry(&host.geom_2d, geometry)?;
            Ok(prepared.bounds())
        }) {
            Ok(Some(bounds)) => {
                out_has_bounds.write(1);
                out_bounds.write(FfiZoneBounds2D {
                    min: bounds.min.to_script(),
                    max: bounds.max.to_script(),
                });
                StatusCode::Ok
            }
            Ok(None) => {
                out_has_bounds.write(0);
                out_bounds.write(FfiZoneBounds2D {
                    min: Vector2::ZERO,
                    max: Vector2::ZERO,
                });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Release a prepared 2D zone geometry handle.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_geometry2d_release(geometry: u64) -> StatusCode {
    acacia_ffi_abi::guard(
        || match with_host_write(|host| Ok(remove_geometry(&mut host.geom_2d, geometry))) {
            Ok(status) => status,
            Err(status) => status,
        },
    )
}

/// Prepare a 3D zone shape under the given placement into a reusable native handle.
///
/// # Safety
/// `points` must be valid for `point_count` readable `Vec3` elements when non-zero.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone_geometry3d_prepare(
    shape: FfiZoneShape3D,
    size: Vec3,
    radius: f32,
    half_height: f32,
    points: *const Vec3,
    point_count: u32,
    translation: Vec3,
    rotation: FfiQuat,
    scale: Vec3,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        // SAFETY: caller supplies `point_count` readable Vec3 elements when point_count > 0.
        let point_slice = match unsafe { slice::<Vec3>(points, point_count) } {
            Ok(slice) => slice,
            Err(err) => return report("points", err),
        };
        let parsed_shape =
            match decode_shape_3d(shape, size.to_script(), radius, half_height, script_slice(point_slice)) {
                Ok(shape) => shape,
                Err(status) => return status,
            };
        let geometry = match ZoneGeometry3D::prepare(&parsed_shape, translation, rotation.into(), scale) {
            Ok(geometry) => geometry,
            Err(err) => return zone_error(err),
        };
        match with_host_write(|host| {
            host.geom_3d.insert(geometry).ok_or_else(|| {
                set_last_error("zone geometry handle table is full");
                StatusCode::PoolFull
            })
        }) {
            Ok(handle) => {
                out.write(handle);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Project a 3D point against a prepared 3D zone geometry handle.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_geometry3d_project(
    geometry: u64,
    point: Vec3,
    out: Out<'_, FfiZoneProjection3D>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        if !point.is_finite() {
            set_last_error("projection point must be finite");
            return StatusCode::InvalidArgument;
        }
        match with_host_read(|host| {
            let prepared = lookup_geometry(&host.geom_3d, geometry)?;
            Ok(prepared.project(point))
        }) {
            Ok(proj) => {
                out.write(FfiZoneProjection3D {
                    point: proj.point.to_script(),
                    distance: proj.distance,
                    inside: u8::from(proj.inside),
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Query the finite world-space bounds of a prepared 3D zone geometry handle.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_geometry3d_bounds(
    geometry: u64,
    out_has_bounds: Out<'_, u8>,
    out_bounds: Out<'_, FfiZoneBounds3D>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_has_bounds.is_null() {
            return report("out_has_bounds", ArgError::Null { len: None });
        }
        if out_bounds.is_null() {
            return report("out_bounds", ArgError::Null { len: None });
        }
        match with_host_read(|host| {
            let prepared = lookup_geometry(&host.geom_3d, geometry)?;
            Ok(prepared.bounds())
        }) {
            Ok(Some(bounds)) => {
                out_has_bounds.write(1);
                out_bounds.write(FfiZoneBounds3D {
                    min: bounds.min.to_script(),
                    max: bounds.max.to_script(),
                });
                StatusCode::Ok
            }
            Ok(None) => {
                out_has_bounds.write(0);
                out_bounds.write(FfiZoneBounds3D {
                    min: Vector3::ZERO,
                    max: Vector3::ZERO,
                });
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Release a prepared 3D zone geometry handle.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone_geometry3d_release(geometry: u64) -> StatusCode {
    acacia_ffi_abi::guard(
        || match with_host_write(|host| Ok(remove_geometry(&mut host.geom_3d, geometry))) {
            Ok(status) => status,
            Err(status) => status,
        },
    )
}

#[cfg(test)]
#[path = "../../tests/ffi/zone/geometry.rs"]
mod tests;
