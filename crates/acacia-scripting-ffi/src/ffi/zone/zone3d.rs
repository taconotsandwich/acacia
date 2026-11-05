//! A `Zone3D`'s authored fields across the scripting boundary.

use acacia_scripting_core::{FfiEntity, FfiZone3D, FfiZoneShape3D, StatusCode};
use acacia_zone::{Zone3D, ZoneShape3D};

use super::{
    check_common, invalid, is_length, null_pointer, profile_bytes, profile_id, read_zone,
    write_zone,
};

const MISSING: &str = "entity has no Zone3D";

/// Check `data`, returning the shape it names.
fn decode(data: &FfiZone3D) -> Result<ZoneShape3D, StatusCode> {
    let shape = match data.shape {
        FfiZoneShape3D::GLOBAL => ZoneShape3D::Global,
        FfiZoneShape3D::BOX => ZoneShape3D::Box,
        FfiZoneShape3D::SPHERE => ZoneShape3D::Sphere,
        _ => return Err(invalid("shape must be 0 (Global), 1 (Box) or 2 (Sphere)")),
    };
    if !data.box_size.is_finite() || data.box_size.min_element() < 0.0 {
        return Err(invalid("box_size must be finite and not negative"));
    }
    if !is_length(data.sphere_radius) {
        return Err(invalid("sphere_radius must be finite and not negative"));
    }
    check_common(data.blend_distance, data.weight)?;
    Ok(shape)
}

fn encode(zone: &Zone3D) -> FfiZone3D {
    FfiZone3D {
        profile: profile_bytes(&zone.profile),
        box_size: zone.box_size,
        sphere_radius: zone.sphere_radius,
        priority: zone.priority,
        blend_distance: zone.blend_distance,
        weight: zone.weight,
        layers: zone.layers,
        shape: match zone.shape {
            ZoneShape3D::Global => FfiZoneShape3D::GLOBAL,
            ZoneShape3D::Box => FfiZoneShape3D::BOX,
            ZoneShape3D::Sphere => FfiZoneShape3D::SPHERE,
        },
    }
}

/// Read a 3D zone's authored fields.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiZone3D`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone3d_get(entity: FfiEntity, out: *mut FfiZone3D) -> StatusCode {
    unsafe { read_zone::<Zone3D, _>(entity, out, MISSING, encode) }
}

/// Update a 3D zone's authored fields in place. Never inserts the
/// component: a missing zone is reported.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiZone3D`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_zone3d_set(
    entity: FfiEntity,
    data: *const FfiZone3D,
) -> StatusCode {
    if data.is_null() {
        return null_pointer();
    }
    let data = unsafe { *data };
    let shape = match decode(&data) {
        Ok(shape) => shape,
        Err(status) => return status,
    };
    write_zone::<Zone3D>(
        entity,
        MISSING,
        |zone| zone.profile.id(),
        profile_id(data.profile),
        |zone, profile| {
            zone.shape = shape;
            zone.box_size = data.box_size;
            zone.sphere_radius = data.sphere_radius;
            zone.priority = data.priority;
            zone.blend_distance = data.blend_distance;
            zone.weight = data.weight;
            zone.layers = data.layers;
            if let Some(profile) = profile {
                zone.profile = profile;
            }
        },
    )
}

#[cfg(test)]
#[path = "../../tests/ffi/zone/zone3d.rs"]
mod tests;
