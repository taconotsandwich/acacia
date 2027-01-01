//! `Spline2D` and `Spline3D` across the scripting boundary: the C ABI C#
//! splines call.
//!
//! A managed spline holds its own points, so sampling is stateless: each call
//! carries the points, builds the spline and asks it. The entity reads copy a
//! node's spline component out for the managed side to hold. Domain `-ffi`
//! crates whose components hold a spline take the 2D point wire codec and
//! [`read_spline2d`] from here.

use acacia_core::{Vector2, Vector3};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::{Entity, World};
use acacia_ffi_abi::{ArgError, Out, guard, query_out_slice, slice};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{FfiQuat, StatusCode, report};
use acacia_spline::engine::spline_tangent_mode_from_u8;
use acacia_spline::{Spline2D, Spline3D, SplineError, SplinePoint2D, SplinePoint3D, SplineTangentMode};

/// One point of a 2D spline on the wire.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiSplinePoint2D {
    pub position: Vector2,
    pub in_tangent: Vector2,
    pub out_tangent: Vector2,
    /// A `SplineTangentMode` discriminant.
    pub mode: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// One point of a 3D spline on the wire.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiSplinePoint3D {
    pub position: Vector3,
    pub in_tangent: Vector3,
    pub out_tangent: Vector3,
    pub roll: f32,
    /// A `SplineTangentMode` discriminant.
    pub mode: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// What a 2D spline holds at one place along it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiSplineSample2D {
    pub position: Vector2,
    pub tangent: Vector2,
    pub rotation: f32,
}

/// What a 3D spline holds at one place along it. The rotation is an `FfiQuat`, the wire
/// form the other exports pass rotations in.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiSplineSample3D {
    pub position: Vector3,
    pub tangent: Vector3,
    pub rotation: FfiQuat,
}

impl Default for FfiSplineSample3D {
    fn default() -> Self {
        Self {
            position: Vector3::ZERO,
            tangent: Vector3::ZERO,
            rotation: acacia_core::Quaternion::IDENTITY.into(),
        }
    }
}

/// The nearest place on a 2D spline to a position.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiSplineNearest2D {
    pub fraction: f32,
    pub position: Vector2,
    pub distance: f32,
}

/// The nearest place on a 3D spline to a position.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiSplineNearest3D {
    pub fraction: f32,
    pub position: Vector3,
    pub distance: f32,
}

fn spline_error(error: SplineError) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

fn decode_mode(raw: u8) -> Result<SplineTangentMode, StatusCode> {
    spline_tangent_mode_from_u8(raw).ok_or_else(|| {
        set_last_error("invalid spline tangent mode");
        StatusCode::InvalidArgument
    })
}

impl FfiSplinePoint2D {
    /// The point this wire value carries; an unknown tangent mode is refused with the
    /// last error set.
    pub fn decode(self) -> Result<SplinePoint2D, StatusCode> {
        Ok(SplinePoint2D {
            position: self.position,
            in_tangent: self.in_tangent,
            out_tangent: self.out_tangent,
            mode: decode_mode(self.mode)?,
        })
    }

    /// The wire value of `point`.
    pub fn encode(point: &SplinePoint2D) -> Self {
        Self {
            position: point.position,
            in_tangent: point.in_tangent,
            out_tangent: point.out_tangent,
            mode: point.mode as u8,
            ..Self::default()
        }
    }
}

impl FfiSplinePoint3D {
    fn decode(self) -> Result<SplinePoint3D, StatusCode> {
        Ok(SplinePoint3D {
            position: self.position,
            in_tangent: self.in_tangent,
            out_tangent: self.out_tangent,
            mode: decode_mode(self.mode)?,
            roll: self.roll,
        })
    }

    fn encode(point: &SplinePoint3D) -> Self {
        Self {
            position: point.position,
            in_tangent: point.in_tangent,
            out_tangent: point.out_tangent,
            roll: point.roll,
            mode: point.mode as u8,
            ..Self::default()
        }
    }
}

/// Reads `count` wire points, decoding each.
///
/// # Safety
/// `points` addresses `count` readable values when `count > 0`.
unsafe fn read_points<R: Copy, P>(
    points: *const R,
    count: u32,
    decode: impl Fn(R) -> Result<P, StatusCode>,
) -> Result<Vec<P>, StatusCode> {
    // SAFETY: the caller supplies `count` readable points.
    let raw = unsafe { slice(points, count) }.map_err(|error| report("points", error))?;
    raw.iter().map(|point| decode(*point)).collect()
}

/// The 2D spline through `count` wire points, closed when `closed` is nonzero; refused
/// with the last error set when a point is invalid.
///
/// # Safety
/// `points` addresses `count` readable values when `count > 0`.
pub unsafe fn read_spline2d(points: *const FfiSplinePoint2D, count: u32, closed: u8) -> Result<Spline2D, StatusCode> {
    // SAFETY: forwarded caller contract.
    let points = unsafe { read_points(points, count, FfiSplinePoint2D::decode) }?;
    Spline2D::default()
        .with_points(points)
        .map(|spline| spline.with_closed(closed != 0))
        .map_err(spline_error)
}

/// # Safety
/// `points` addresses `count` readable values when `count > 0`.
unsafe fn spline3d(points: *const FfiSplinePoint3D, count: u32, closed: u8) -> Result<Spline3D, StatusCode> {
    // SAFETY: forwarded caller contract.
    let points = unsafe { read_points(points, count, FfiSplinePoint3D::decode) }?;
    Spline3D::default()
        .with_points(points)
        .map(|spline| spline.with_closed(closed != 0))
        .map_err(spline_error)
}

fn finite(name: &str, value: f32) -> Result<(), StatusCode> {
    if value.is_finite() {
        Ok(())
    } else {
        set_last_error(&format!("{name} must be finite"));
        Err(StatusCode::InvalidArgument)
    }
}

fn status(result: Result<(), StatusCode>) -> StatusCode {
    result.err().unwrap_or(StatusCode::Ok)
}

fn required<T>(name: &'static str, out: &Out<'_, T>) -> Result<(), StatusCode> {
    if out.is_null() {
        Err(report(name, ArgError::Null { len: None }))
    } else {
        Ok(())
    }
}

/// Writes `points` into a caller buffer of `capacity` slots and their count into
/// `out_count`, refusing a buffer too small to hold them; a null buffer only asks
/// for the count.
///
/// # Safety
/// `out_points` addresses `capacity` writable values when non-null.
unsafe fn write_points<R>(
    points: impl ExactSizeIterator<Item = R>,
    out_points: *mut R,
    capacity: u32,
    out_count: Out<'_, u32>,
) -> Result<(), StatusCode> {
    // SAFETY: forwarded caller contract; a null buffer is never touched.
    let slots = unsafe { query_out_slice(out_points, capacity) }.map_err(|error| report("out_points", error))?;
    let count = points.len();
    out_count.write(count as u32);
    if out_points.is_null() {
        return Ok(());
    }
    if slots.len() < count {
        set_last_error("InsufficientCapacity: insufficient spline point buffer capacity");
        return Err(StatusCode::InvalidArgument);
    }
    for (slot, point) in slots.iter_mut().zip(points) {
        slot.write(point);
    }
    Ok(())
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn read_spline<C: acacia_ecs::Component, T>(
    entity: FfiEntity,
    missing: &str,
    read: impl FnOnce(&C) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    let entity = Entity::from(entity);
    read_world(|world: &World| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let spline = world.get_component::<C>(entity).ok_or_else(|| {
            set_last_error(missing);
            StatusCode::ComponentNotFound
        })?;
        read(&spline)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

/// Check that 2D spline points are finite, carry known tangent modes and are few enough.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint2D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline2d_validate(points: *const FfiSplinePoint2D, count: u32) -> StatusCode {
    // SAFETY: forwarded caller contract.
    guard(|| status(unsafe { read_spline2d(points, count, 0) }.map(drop)))
}

/// The length of a 2D spline.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint2D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline2d_length(
    points: *const FfiSplinePoint2D,
    count: u32,
    closed: u8,
    out_length: Out<'_, f32>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_length", &out_length)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { read_spline2d(points, count, closed) }?;
            out_length.write(spline.length());
            Ok(())
        })())
    })
}

/// The position, unit tangent and rotation of a 2D spline at a fraction, or at a
/// distance along it when `by_distance` is nonzero.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint2D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline2d_sample(
    points: *const FfiSplinePoint2D,
    count: u32,
    closed: u8,
    at: f32,
    by_distance: u8,
    out_sample: Out<'_, FfiSplineSample2D>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_sample", &out_sample)?;
            finite("at", at)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { read_spline2d(points, count, closed) }?;
            out_sample.write(if by_distance != 0 {
                FfiSplineSample2D {
                    position: spline.position_at_distance(at),
                    tangent: spline.tangent_at_distance(at),
                    rotation: spline.rotation_at_distance(at),
                }
            } else {
                FfiSplineSample2D {
                    position: spline.position_at(at),
                    tangent: spline.tangent_at(at),
                    rotation: spline.rotation_at(at),
                }
            });
            Ok(())
        })())
    })
}

/// The nearest place on a 2D spline to `position`. `out_found` is 0 for a spline
/// without a segment, and `out_nearest` is then left alone.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint2D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline2d_closest_point(
    points: *const FfiSplinePoint2D,
    count: u32,
    closed: u8,
    position: Vector2,
    out_found: Out<'_, u8>,
    out_nearest: Out<'_, FfiSplineNearest2D>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_found", &out_found)?;
            required("out_nearest", &out_nearest)?;
            finite("position.x", position.x)?;
            finite("position.y", position.y)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { read_spline2d(points, count, closed) }?;
            let nearest = spline.closest_point(position);
            out_found.write(u8::from(nearest.is_some()));
            if let Some(nearest) = nearest {
                out_nearest.write(FfiSplineNearest2D {
                    fraction: nearest.fraction,
                    position: nearest.position,
                    distance: nearest.distance,
                });
            }
            Ok(())
        })())
    })
}

/// A 2D spline's points with one inserted at `fraction` that keeps its shape.
/// `out_count` is the inserted spline's point count, or 0 when the spline cannot
/// split; a null `out_points` only asks for the count.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint2D` values when `count > 0`,
/// and `out_points` addresses `capacity` writable values when non-null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline2d_split(
    points: *const FfiSplinePoint2D,
    count: u32,
    closed: u8,
    fraction: f32,
    out_points: *mut FfiSplinePoint2D,
    capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_count", &out_count)?;
            finite("fraction", fraction)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { read_spline2d(points, count, closed) }?;
            let split = spline.split(fraction);
            let points = split.as_ref().map_or(&[][..], Spline2D::points);
            // SAFETY: forwarded caller contract.
            unsafe {
                write_points(
                    points.iter().map(FfiSplinePoint2D::encode),
                    out_points,
                    capacity,
                    out_count,
                )
            }
        })())
    })
}

/// Copy an entity's `Spline2D` component: its points into a buffer of `capacity`
/// slots, their count into `out_count` and whether it is closed into `out_closed`.
/// A null `out_points` only asks for the count.
///
/// # Safety
/// `out_points` addresses `capacity` writable `FfiSplinePoint2D` values when non-null.
#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline2d_get(
    entity: FfiEntity,
    out_points: *mut FfiSplinePoint2D,
    capacity: u32,
    out_count: Out<'_, u32>,
    out_closed: Out<'_, u8>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_count", &out_count)?;
            required("out_closed", &out_closed)?;
            read_spline(entity, "entity has no Spline2D", |spline: &Spline2D| {
                out_closed.write(u8::from(spline.closed()));
                // SAFETY: forwarded caller contract.
                unsafe {
                    write_points(
                        spline.points().iter().map(FfiSplinePoint2D::encode),
                        out_points,
                        capacity,
                        out_count,
                    )
                }
            })
        })())
    })
}

/// Check that 3D spline points are finite, carry known tangent modes and are few enough.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint3D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline3d_validate(points: *const FfiSplinePoint3D, count: u32) -> StatusCode {
    // SAFETY: forwarded caller contract.
    guard(|| status(unsafe { spline3d(points, count, 0) }.map(drop)))
}

/// The length of a 3D spline.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint3D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline3d_length(
    points: *const FfiSplinePoint3D,
    count: u32,
    closed: u8,
    out_length: Out<'_, f32>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_length", &out_length)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { spline3d(points, count, closed) }?;
            out_length.write(spline.length());
            Ok(())
        })())
    })
}

/// The position, unit tangent and rotation of a 3D spline at a fraction, or at a
/// distance along it when `by_distance` is nonzero.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint3D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline3d_sample(
    points: *const FfiSplinePoint3D,
    count: u32,
    closed: u8,
    at: f32,
    by_distance: u8,
    out_sample: Out<'_, FfiSplineSample3D>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_sample", &out_sample)?;
            finite("at", at)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { spline3d(points, count, closed) }?;
            out_sample.write(if by_distance != 0 {
                FfiSplineSample3D {
                    position: spline.position_at_distance(at),
                    tangent: spline.tangent_at_distance(at),
                    rotation: spline.rotation_at_distance(at).into(),
                }
            } else {
                FfiSplineSample3D {
                    position: spline.position_at(at),
                    tangent: spline.tangent_at(at),
                    rotation: spline.rotation_at(at).into(),
                }
            });
            Ok(())
        })())
    })
}

/// The nearest place on a 3D spline to `position`. `out_found` is 0 for a spline
/// without a segment, and `out_nearest` is then left alone.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint3D` values when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline3d_closest_point(
    points: *const FfiSplinePoint3D,
    count: u32,
    closed: u8,
    position: Vector3,
    out_found: Out<'_, u8>,
    out_nearest: Out<'_, FfiSplineNearest3D>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_found", &out_found)?;
            required("out_nearest", &out_nearest)?;
            finite("position.x", position.x)?;
            finite("position.y", position.y)?;
            finite("position.z", position.z)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { spline3d(points, count, closed) }?;
            let nearest = spline.closest_point(position);
            out_found.write(u8::from(nearest.is_some()));
            if let Some(nearest) = nearest {
                out_nearest.write(FfiSplineNearest3D {
                    fraction: nearest.fraction,
                    position: nearest.position,
                    distance: nearest.distance,
                });
            }
            Ok(())
        })())
    })
}

/// A 3D spline's points with one inserted at `fraction` that keeps its shape.
/// `out_count` is the inserted spline's point count, or 0 when the spline cannot
/// split; a null `out_points` only asks for the count.
///
/// # Safety
/// `points` addresses `count` readable `FfiSplinePoint3D` values when `count > 0`,
/// and `out_points` addresses `capacity` writable values when non-null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline3d_split(
    points: *const FfiSplinePoint3D,
    count: u32,
    closed: u8,
    fraction: f32,
    out_points: *mut FfiSplinePoint3D,
    capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_count", &out_count)?;
            finite("fraction", fraction)?;
            // SAFETY: forwarded caller contract.
            let spline = unsafe { spline3d(points, count, closed) }?;
            let split = spline.split(fraction);
            let points = split.as_ref().map_or(&[][..], Spline3D::points);
            // SAFETY: forwarded caller contract.
            unsafe {
                write_points(
                    points.iter().map(FfiSplinePoint3D::encode),
                    out_points,
                    capacity,
                    out_count,
                )
            }
        })())
    })
}

/// Copy an entity's `Spline3D` component: its points into a buffer of `capacity`
/// slots, their count into `out_count` and whether it is closed into `out_closed`.
/// A null `out_points` only asks for the count.
///
/// # Safety
/// `out_points` addresses `capacity` writable `FfiSplinePoint3D` values when non-null.
#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_spline3d_get(
    entity: FfiEntity,
    out_points: *mut FfiSplinePoint3D,
    capacity: u32,
    out_count: Out<'_, u32>,
    out_closed: Out<'_, u8>,
) -> StatusCode {
    guard(|| {
        status((|| {
            required("out_count", &out_count)?;
            required("out_closed", &out_closed)?;
            read_spline(entity, "entity has no Spline3D", |spline: &Spline3D| {
                out_closed.write(u8::from(spline.closed()));
                // SAFETY: forwarded caller contract.
                unsafe {
                    write_points(
                        spline.points().iter().map(FfiSplinePoint3D::encode),
                        out_points,
                        capacity,
                        out_count,
                    )
                }
            })
        })())
    })
}

/// Keep every export in the program image; `acacia-runtime` calls it from its
/// package FFI registration.
pub fn register() {
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "spline",
    exports: [
        acacia_spline2d_closest_point,
        #[cfg(feature = "dimension-2d")]
        acacia_spline2d_get,
        acacia_spline2d_length,
        acacia_spline2d_sample,
        acacia_spline2d_split,
        acacia_spline2d_validate,
        acacia_spline3d_closest_point,
        #[cfg(feature = "dimension-3d")]
        acacia_spline3d_get,
        acacia_spline3d_length,
        acacia_spline3d_sample,
        acacia_spline3d_split,
        acacia_spline3d_validate,
    ],
}

#[cfg(test)]
#[path = "tests/spline.rs"]
mod tests;
