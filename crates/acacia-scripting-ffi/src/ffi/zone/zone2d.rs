//! A `Zone2D`'s authored fields across the scripting boundary.

use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::{FfiEntity, FfiZone2D, FfiZoneShape2D, StatusCode, report};
use acacia_zone::{Zone2D, ZoneShape2D};

use super::{check_common, invalid, is_length, profile_bytes, profile_id, read_zone, write_zone};

const MISSING: &str = "entity has no Zone2D";

/// Check `data`, returning the shape it names.
fn decode(data: &FfiZone2D) -> Result<ZoneShape2D, StatusCode> {
    let shape = match data.shape {
        FfiZoneShape2D::GLOBAL => ZoneShape2D::Global,
        FfiZoneShape2D::RECT => ZoneShape2D::Rect,
        FfiZoneShape2D::CIRCLE => ZoneShape2D::Circle,
        _ => return Err(invalid("shape must be 0 (Global), 1 (Rect) or 2 (Circle)")),
    };
    if !data.rect_size.is_finite() || data.rect_size.min_element() < 0.0 {
        return Err(invalid("rect_size must be finite and not negative"));
    }
    if !is_length(data.circle_radius) {
        return Err(invalid("circle_radius must be finite and not negative"));
    }
    check_common(data.blend_distance, data.weight)?;
    Ok(shape)
}

fn encode(zone: &Zone2D) -> FfiZone2D {
    FfiZone2D {
        profile: profile_bytes(&zone.profile),
        rect_size: zone.rect_size,
        circle_radius: zone.circle_radius,
        priority: zone.priority,
        blend_distance: zone.blend_distance,
        weight: zone.weight,
        layers: zone.layers,
        shape: match zone.shape {
            ZoneShape2D::Global => FfiZoneShape2D::GLOBAL,
            ZoneShape2D::Rect => FfiZoneShape2D::RECT,
            ZoneShape2D::Circle => FfiZoneShape2D::CIRCLE,
        },
    }
}

/// Read a 2D zone's authored fields.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone2d_get(entity: FfiEntity, out: Out<'_, FfiZone2D>) -> StatusCode {
    read_zone::<Zone2D, _>(entity, out, MISSING, encode)
}

/// Update a 2D zone's authored fields in place. Never inserts the
/// component: a missing zone is reported.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_zone2d_set(entity: FfiEntity, data: In<'_, FfiZone2D>) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    let shape = match decode(&data) {
        Ok(shape) => shape,
        Err(status) => return status,
    };
    write_zone::<Zone2D>(
        entity,
        MISSING,
        |zone| zone.profile.id(),
        profile_id(data.profile),
        |zone, profile| {
            zone.shape = shape;
            zone.rect_size = data.rect_size;
            zone.circle_radius = data.circle_radius;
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
#[path = "../../tests/ffi/zone/zone2d.rs"]
mod tests;
