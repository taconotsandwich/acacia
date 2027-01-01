//! The constants, validation helpers, and FFI conversions of `Rigidbody2D`
//! shared across the 2D physics entry points using the bindgen-generated
//! structs in [`crate::ffi_types`].

use acacia_core::BodyType;
use acacia_physics2d::components::{Interpolation, Rigidbody2D};
use acacia_scripting_core::ffi::validation::{invalid_arg, require_non_negative, require_positive};
use acacia_scripting_core::{FfiBodyType, StatusCode};

use crate::ffi_types::{FfiBVec2, FfiRigidbody2D};

pub const INTERPOLATION_2D_NONE: u8 = 0;
pub const INTERPOLATION_2D_INTERPOLATE: u8 = 1;

fn body_type_from_ffi(value: FfiBodyType) -> Result<BodyType, StatusCode> {
    acacia_core::engine::body_type_from_u8(value.0).map_or_else(|| invalid_arg("invalid BodyType"), Ok)
}

fn body_type_to_ffi(value: BodyType) -> FfiBodyType {
    FfiBodyType(value as u8)
}

fn interpolation_from_u8(value: u8) -> Result<Interpolation, StatusCode> {
    match value {
        INTERPOLATION_2D_NONE => Ok(Interpolation::None),
        INTERPOLATION_2D_INTERPOLATE => Ok(Interpolation::Interpolate),
        _ => invalid_arg("invalid Interpolation"),
    }
}

fn interpolation_to_u8(value: Interpolation) -> u8 {
    match value {
        Interpolation::None => 0,
        Interpolation::Interpolate => 1,
    }
}

pub fn rigidbody_to_ffi(rb: Rigidbody2D) -> FfiRigidbody2D {
    let (has_mass_override, mass_override) = match rb.mass_override() {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody2D {
        gravity_scale: rb.gravity_scale(),
        linear_damping: rb.linear_damping(),
        angular_damping: rb.angular_damping(),
        mass_override,
        world_id: rb.world_id(),
        freeze_position: FfiBVec2 {
            x: rb.freeze_position().x as u8,
            y: rb.freeze_position().y as u8,
        },
        body_type: body_type_to_ffi(rb.body_type()),
        freeze_rotation: rb.freeze_rotation() as u8,
        ccd_enabled: rb.ccd_enabled() as u8,
        has_mass_override,
        interpolation: interpolation_to_u8(rb.interpolation()),
    }
}

pub fn rigidbody_from_ffi(ffi: FfiRigidbody2D) -> Result<Rigidbody2D, StatusCode> {
    let mut rb = Rigidbody2D::default()
        .with_body_type(body_type_from_ffi(ffi.body_type)?)
        .with_freeze_rotation(ffi.freeze_rotation != 0)
        .with_freeze_position(acacia_core::BVec2::new(
            ffi.freeze_position.x != 0,
            ffi.freeze_position.y != 0,
        ))
        .with_ccd_enabled(ffi.ccd_enabled != 0)
        .with_world_id(ffi.world_id)
        .with_interpolation(interpolation_from_u8(ffi.interpolation)?);
    rb.set_gravity_scale(require_non_negative(ffi.gravity_scale, "2D rigidbody gravity scale")?);
    rb.set_linear_damping(require_non_negative(ffi.linear_damping, "2D rigidbody linear damping")?);
    rb.set_angular_damping(require_non_negative(
        ffi.angular_damping,
        "2D rigidbody angular damping",
    )?);
    let mass_override = if ffi.has_mass_override != 0 {
        Some(require_positive(ffi.mass_override, "2D rigidbody mass override")?)
    } else {
        None
    };
    rb.set_mass_override(mass_override);
    Ok(rb)
}
