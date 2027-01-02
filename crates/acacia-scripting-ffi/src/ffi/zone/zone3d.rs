//! A `Zone3D`'s authored fields and point buffer across the scripting boundary.

use acacia_core::{AssetId, Vector3};
use acacia_curve::Curve;
use acacia_ecs::{Entity, World};
use acacia_ffi_abi::{ArgError, In, Out, query_out_slice, slice};
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, FfiZone3D, FfiZoneShape3D, StatusCode, report};
use acacia_zone::engine::ZoneProfileHandle;
use acacia_zone::{Zone3D, ZoneError, ZoneLayerMask, ZoneShape3D};

use super::{
    FNV_OFFSET, FfiCurveKey, ZoneFfiComponent, ZoneRevisions, combine_revision, fnv_write, invalid_shape,
    profile_bytes, read_falloff, read_zone, read_zone_with_world, set_zone, write_falloff, zone_error,
};

const MISSING: &str = "entity has no Zone3D";

fn revision_of(world: &World, entity: Entity, zone: &Zone3D) -> u64 {
    let seq = world
        .get_resource::<ZoneRevisions>()
        .map_or(0, |revisions| revisions.seq_3d(entity));
    let mut hash = FNV_OFFSET;
    match zone.shape() {
        ZoneShape3D::Global => fnv_write(&mut hash, &[0]),
        ZoneShape3D::Box { size, .. } => {
            fnv_write(&mut hash, &[1]);
            fnv_write(&mut hash, &size.x.to_bits().to_le_bytes());
            fnv_write(&mut hash, &size.y.to_bits().to_le_bytes());
            fnv_write(&mut hash, &size.z.to_bits().to_le_bytes());
        }
        ZoneShape3D::Sphere { radius, .. } => {
            fnv_write(&mut hash, &[2]);
            fnv_write(&mut hash, &radius.to_bits().to_le_bytes());
        }
        ZoneShape3D::Capsule {
            radius, half_height, ..
        } => {
            fnv_write(&mut hash, &[3]);
            fnv_write(&mut hash, &radius.to_bits().to_le_bytes());
            fnv_write(&mut hash, &half_height.to_bits().to_le_bytes());
        }
        ZoneShape3D::Cylinder {
            radius, half_height, ..
        } => {
            fnv_write(&mut hash, &[4]);
            fnv_write(&mut hash, &radius.to_bits().to_le_bytes());
            fnv_write(&mut hash, &half_height.to_bits().to_le_bytes());
        }
        ZoneShape3D::ConvexHull { points, .. } => {
            fnv_write(&mut hash, &[5]);
            fnv_write(&mut hash, &(points.len() as u64).to_le_bytes());
            for p in points {
                fnv_write(&mut hash, &p.x.to_bits().to_le_bytes());
                fnv_write(&mut hash, &p.y.to_bits().to_le_bytes());
                fnv_write(&mut hash, &p.z.to_bits().to_le_bytes());
            }
        }
        shape => fnv_write(&mut hash, format!("{shape:?}").as_bytes()),
    }
    fnv_write(&mut hash, &zone.priority().to_le_bytes());
    fnv_write(&mut hash, &zone.blend_distance().to_bits().to_le_bytes());
    fnv_write(&mut hash, &zone.weight().to_bits().to_le_bytes());
    fnv_write(&mut hash, &zone.layers().value().to_le_bytes());
    fnv_write(&mut hash, zone.profile().id().value().as_bytes());
    combine_revision(seq, hash)
}

pub(super) fn decode_shape_3d(
    shape: FfiZoneShape3D,
    size: Vector3,
    radius: f32,
    half_height: f32,
    points: &[Vector3],
) -> Result<ZoneShape3D, StatusCode> {
    if shape != FfiZoneShape3D::CONVEX_HULL && !points.is_empty() {
        return invalid_shape("points span must be empty when shape is not ConvexHull");
    }
    let decoded = match shape {
        FfiZoneShape3D::GLOBAL => ZoneShape3D::Global,
        FfiZoneShape3D::BOX => ZoneShape3D::cuboid(size),
        FfiZoneShape3D::SPHERE => ZoneShape3D::sphere(radius),
        FfiZoneShape3D::CAPSULE => ZoneShape3D::capsule(radius, half_height),
        FfiZoneShape3D::CYLINDER => ZoneShape3D::cylinder(radius, half_height),
        FfiZoneShape3D::CONVEX_HULL => ZoneShape3D::convex_hull(points.to_vec()),
        _ => return invalid_shape("shape must be 0..=5 (Global, Box, Sphere, Capsule, Cylinder, ConvexHull)"),
    };
    decoded.validate().map_err(zone_error)?;
    Ok(decoded)
}

fn decode(data: &FfiZone3D, points: &[Vector3]) -> Result<ZoneShape3D, StatusCode> {
    let shape = decode_shape_3d(data.shape, data.size, data.radius, data.half_height, points)?;
    Zone3D::default()
        .with_shape(shape.clone())
        .and_then(|zone| zone.with_blend_distance(data.blend_distance))
        .and_then(|zone| zone.with_weight(data.weight))
        .map_err(zone_error)?;
    Ok(shape)
}

fn encode(world: &World, entity: Entity, zone: &Zone3D) -> FfiZone3D {
    let (shape, size, radius, half_height, point_count) = match zone.shape() {
        ZoneShape3D::Global => (FfiZoneShape3D::GLOBAL, Vector3::ZERO, 0.0, 0.0, 0),
        ZoneShape3D::Box { size, .. } => (FfiZoneShape3D::BOX, *size, 0.0, 0.0, 0),
        ZoneShape3D::Sphere { radius, .. } => (FfiZoneShape3D::SPHERE, Vector3::ZERO, *radius, 0.0, 0),
        ZoneShape3D::Capsule {
            radius, half_height, ..
        } => (FfiZoneShape3D::CAPSULE, Vector3::ZERO, *radius, *half_height, 0),
        ZoneShape3D::Cylinder {
            radius, half_height, ..
        } => (FfiZoneShape3D::CYLINDER, Vector3::ZERO, *radius, *half_height, 0),
        ZoneShape3D::ConvexHull { points, .. } => (
            FfiZoneShape3D::CONVEX_HULL,
            Vector3::ZERO,
            0.0,
            0.0,
            u32::try_from(points.len()).unwrap_or(u32::MAX),
        ),
        shape => unreachable!("{shape:?} has no C ABI form"),
    };
    FfiZone3D {
        profile: profile_bytes(zone.profile_handle()),
        revision: revision_of(world, entity, zone),
        size,
        radius,
        half_height,
        point_count,
        priority: zone.priority(),
        blend_distance: zone.blend_distance(),
        weight: zone.weight(),
        layers: zone.layers().value(),
        shape,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad_tail: 0,
    }
}

/// Read a 3D zone's authored header and active scalar slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone3d_get(entity: FfiEntity, out: Out<'_, FfiZone3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_zone::<Zone3D, _>(entity, out, MISSING, encode))
}

/// Copy a 3D zone convex hull's points if the component revision still matches.
///
/// # Safety
/// `out_points` must be valid for `capacity` writable `Vector3` elements when non-null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone3d_get_points(
    entity: FfiEntity,
    expected_revision: u64,
    out_points: *mut Vector3,
    capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_required.is_null() {
            return report("out_required", ArgError::Null { len: None });
        }
        // SAFETY: caller supplies `capacity` writable Vector3 slots when non-null; null queries required length.
        let out_slice = match unsafe { query_out_slice::<Vector3>(out_points, capacity) } {
            Ok(slice) => slice,
            Err(err) => return report("out_points", err),
        };
        read_zone_with_world::<Zone3D>(entity, MISSING, |world, entity, zone| {
            if revision_of(world, entity, zone) != expected_revision {
                set_last_error("zone component revision mismatch");
                return StatusCode::InvalidArgument;
            }
            let points = match zone.shape() {
                ZoneShape3D::ConvexHull { points, .. } => points.as_slice(),
                _ => &[],
            };
            let Ok(required) = u32::try_from(points.len()) else {
                set_last_error("convex hull point count overflows u32");
                return StatusCode::InvalidArgument;
            };
            out_required.write(required);
            if out_slice.len() < points.len() {
                set_last_error("InsufficientCapacity: insufficient zone point buffer capacity");
                return StatusCode::InvalidArgument;
            }
            for (slot, point) in out_slice.iter_mut().zip(points) {
                slot.write(*point);
            }
            StatusCode::Ok
        })
    })
}

impl ZoneFfiComponent for Zone3D {
    type Raw = FfiZone3D;
    type Point = Vector3;
    type Shape = ZoneShape3D;
    const MISSING: &'static str = MISSING;

    fn decode(raw: &FfiZone3D, points: &[Vector3]) -> Result<ZoneShape3D, StatusCode> {
        decode(raw, points)
    }

    fn current_profile(zone: &Self) -> AssetId {
        zone.profile().id()
    }

    fn raw_profile(raw: &FfiZone3D) -> [u8; 16] {
        raw.profile
    }

    fn apply(
        zone: &mut Self,
        shape: ZoneShape3D,
        d: &FfiZone3D,
        profile: Option<Handle<acacia_zone::ZoneProfile>>,
    ) -> Result<(), ZoneError> {
        zone.set_shape(shape)?;
        zone.set_priority(d.priority);
        zone.set_blend_distance(d.blend_distance)?;
        zone.set_weight(d.weight)?;
        zone.set_layers(ZoneLayerMask::new(d.layers));
        if let Some(profile) = profile {
            zone.set_profile_handle(profile);
        }
        Ok(())
    }

    fn bump_rev(revisions: &mut ZoneRevisions, entity: Entity) {
        revisions.bump_3d(entity);
    }

    fn falloff(zone: &Self) -> Option<&Curve<f32>> {
        zone.falloff()
    }

    fn set_falloff(zone: &mut Self, falloff: Option<Curve<f32>>) -> Result<(), ZoneError> {
        zone.set_falloff(falloff)
    }
}

/// Validate and update a 3D zone's authored fields in place. Never inserts the
/// component: a missing zone is reported.
///
/// # Safety
/// `points` must be valid for `point_count` readable `Vector3` elements when non-zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone3d_set(
    entity: FfiEntity,
    data: In<'_, FfiZone3D>,
    points: *const Vector3,
    point_count: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller supplies `point_count` readable Vector3 elements when point_count > 0.
        let point_slice = match unsafe { slice::<Vector3>(points, point_count) } {
            Ok(slice) => slice,
            Err(err) => return report("points", err),
        };
        set_zone::<Zone3D>(entity, data, point_slice)
    })
}

/// Copy a 3D zone's falloff curve keys and write their count, interpolation
/// and extrapolations; a zone that fades linearly has no curve and writes a
/// count of zero.
///
/// # Safety
/// `out_keys` must be valid for `capacity` writable keys when non-null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone3d_get_falloff(
    entity: FfiEntity,
    out_keys: *mut FfiCurveKey,
    capacity: u32,
    out_count: Out<'_, u32>,
    out_interpolation: Out<'_, u8>,
    out_pre_extrapolation: Out<'_, u8>,
    out_post_extrapolation: Out<'_, u8>,
) -> StatusCode {
    let sampling = [out_interpolation, out_pre_extrapolation, out_post_extrapolation];
    // SAFETY: the caller supplies `capacity` writable keys when non-null.
    acacia_ffi_abi::guard(|| unsafe { read_falloff::<Zone3D>(entity, out_keys, capacity, out_count, sampling) })
}

/// Set a 3D zone's falloff curve from keys normalized over [0, 1], or clear
/// it with no keys. Never inserts the component: a missing zone is reported.
///
/// # Safety
/// `keys` must be valid for `count` readable keys when `count` is non-zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone3d_set_falloff(
    entity: FfiEntity,
    keys: *const FfiCurveKey,
    count: u32,
    interpolation: u8,
    pre_extrapolation: u8,
    post_extrapolation: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller supplies `count` readable keys when count > 0.
        let keys = match unsafe { slice::<FfiCurveKey>(keys, count) } {
            Ok(keys) => keys,
            Err(err) => return report("keys", err),
        };
        write_falloff::<Zone3D>(entity, keys, [interpolation, pre_extrapolation, post_extrapolation])
    })
}

#[cfg(test)]
#[path = "../../tests/ffi/zone/zone3d.rs"]
mod tests;
