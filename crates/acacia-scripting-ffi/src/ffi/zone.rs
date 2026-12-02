//! The authored fields of a `Zone2D` and a `Zone3D` across the scripting
//! boundary.
//!
//! Both setters update a zone in place and never insert one. They check
//! every field before they write, and a new profile id starts loading
//! through the world's asset server, as it does for a zone read from a node
//! file.

#[cfg(feature = "dimension-2d")]
mod zone2d;
#[cfg(feature = "dimension-3d")]
mod zone3d;

#[cfg(feature = "dimension-2d")]
pub use zone2d::{acacia_zone2d_get, acacia_zone2d_set};
#[cfg(feature = "dimension-3d")]
pub use zone3d::{acacia_zone3d_get, acacia_zone3d_set};

use acacia_core::{AssetId, AssetRef, Entity};
use acacia_loader::Handle;
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, read_world, write_component_or_report};
use acacia_scripting_core::ffi::validation::invalid_arg;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_zone::ZoneProfile;

fn check_not_negative(value: f32, name: &str) -> Result<(), StatusCode> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        invalid_arg(&format!("{name} must be finite and not negative"))
    }
}

/// Checks the non-negative radius, extent vector, blend distance, and weight
/// shared by 2D and 3D zones.
fn check_zone_fields(
    extent_finite_non_neg: bool,
    extent_label: &str,
    radius: f32,
    radius_label: &str,
    blend_distance: f32,
    weight: f32,
) -> Result<(), StatusCode> {
    if !extent_finite_non_neg {
        return invalid_arg(&format!("{extent_label} must be finite and not negative"));
    }
    check_not_negative(radius, radius_label)?;
    check_not_negative(blend_distance, "blend_distance")?;
    if !(0.0..=1.0).contains(&weight) {
        return invalid_arg("weight must be in [0, 1]");
    }
    Ok(())
}

fn profile_bytes(profile: &Handle<ZoneProfile>) -> [u8; 16] {
    AssetRef::<ZoneProfile>::new(profile.id()).to_bytes()
}

fn profile_id(bytes: [u8; 16]) -> AssetId {
    AssetRef::<ZoneProfile>::from_bytes(bytes).id()
}

/// Encode the entity's zone of type `Z` into `out`.
fn read_zone<Z: 'static, F>(
    entity: FfiEntity,
    out: Out<'_, F>,
    missing: &str,
    encode: impl FnOnce(&Z) -> F,
) -> StatusCode {
    if out.is_null() {
        return report("out", acacia_scripting_core::abi::ArgError::Null { len: None });
    }
    read_component_or_report::<Z, _>(Entity::from(entity), missing, |zone| {
        out.write(encode(zone));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Decode and apply checked fields into an existing zone component of type `Z`.
fn set_zone<Z: 'static, F: Copy, S>(
    entity: FfiEntity,
    data: In<'_, F>,
    missing: &str,
    decode: impl FnOnce(&F) -> Result<S, StatusCode>,
    current_profile: impl FnOnce(&Z) -> AssetId,
    raw_profile: impl FnOnce(&F) -> [u8; 16],
    apply: impl FnOnce(&mut Z, S, &F, Option<Handle<ZoneProfile>>),
) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    let shape = match decode(&data) {
        Ok(shape) => shape,
        Err(status) => return status,
    };
    let entity = Entity::from(entity);
    let current = match read_component_or_report::<Z, _>(entity, missing, current_profile) {
        Ok(current) => current,
        Err(status) => return status,
    };
    let next_profile = profile_id(raw_profile(&data));
    let handle = (current != next_profile)
        .then(|| read_world(|world| acacia_zone::ZoneProfile::load(world, next_profile)))
        .flatten();
    write_component_or_report::<Z, _>(entity, missing, |zone| {
        apply(zone, shape, &data, handle);
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

fn invalid_shape<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}
