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
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_component_or_report, read_world, write_component_or_report,
};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_zone::ZoneProfile;

fn invalid(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn null_pointer() -> StatusCode {
    set_last_error("null pointer argument");
    StatusCode::InvalidArgument
}

fn is_length(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

/// Check the fields every zone carries, whatever its shape.
fn check_common(blend_distance: f32, weight: f32) -> Result<(), StatusCode> {
    if !is_length(blend_distance) {
        return Err(invalid("blend_distance must be finite and not negative"));
    }
    if !(0.0..=1.0).contains(&weight) {
        return Err(invalid("weight must be in [0, 1]"));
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
///
/// # Safety
///
/// `out` must be null or point to a valid, writable `F`.
unsafe fn read_zone<Z: 'static, F>(
    entity: FfiEntity,
    out: *mut F,
    missing: &str,
    encode: impl FnOnce(&Z) -> F,
) -> StatusCode {
    if out.is_null() {
        return null_pointer();
    }
    read_component_or_report::<Z, _>(Entity::from(entity), missing, |zone| {
        unsafe { *out = encode(zone) };
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Write checked fields into the entity's zone of type `Z` with `apply`,
/// which also gets the new profile handle when `profile` differs from the
/// zone's current one (`current_profile`).
fn write_zone<Z: 'static>(
    entity: FfiEntity,
    missing: &str,
    current_profile: impl FnOnce(&Z) -> AssetId,
    profile: AssetId,
    apply: impl FnOnce(&mut Z, Option<Handle<ZoneProfile>>),
) -> StatusCode {
    let entity = Entity::from(entity);
    let current = match read_component_or_report::<Z, _>(entity, missing, current_profile) {
        Ok(current) => current,
        Err(status) => return status,
    };
    let handle = (current != profile)
        .then(|| read_world(|world| acacia_zone::profile_handle(world, profile)))
        .flatten();
    write_component_or_report::<Z, _>(entity, missing, |zone| {
        apply(zone, handle);
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}
