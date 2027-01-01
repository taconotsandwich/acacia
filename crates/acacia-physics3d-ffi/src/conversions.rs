use crate::ffi_types::{FfiBVec3, FfiRigidbody3D};
use acacia_core::BodyType;
use acacia_physics3d::Rigidbody3D;
use acacia_scripting_core::FfiBodyType;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::validation::{invalid_arg, require_non_negative, require_positive};

pub fn body_type_to_ffi(bt: BodyType) -> FfiBodyType {
    FfiBodyType(bt as u8)
}

pub fn body_type_from_ffi(bt: FfiBodyType) -> Result<BodyType, StatusCode> {
    acacia_core::engine::body_type_from_u8(bt.0).map_or_else(|| invalid_arg("invalid BodyType"), Ok)
}

pub fn rigidbody_to_ffi(rb: Rigidbody3D) -> FfiRigidbody3D {
    let (has_mass_override, mass_override) = match rb.mass_override() {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody3D {
        gravity_scale: rb.gravity_scale(),
        linear_damping: rb.linear_damping(),
        angular_damping: rb.angular_damping(),
        mass_override,
        freeze_rotation: FfiBVec3 {
            x: rb.freeze_rotation().x as u8,
            y: rb.freeze_rotation().y as u8,
            z: rb.freeze_rotation().z as u8,
        },
        freeze_position: FfiBVec3 {
            x: rb.freeze_position().x as u8,
            y: rb.freeze_position().y as u8,
            z: rb.freeze_position().z as u8,
        },
        body_type: body_type_to_ffi(rb.body_type()),
        ccd_enabled: rb.ccd_enabled() as u8,
        has_mass_override,
    }
}

pub fn rigidbody_from_ffi(ffi: FfiRigidbody3D) -> Result<Rigidbody3D, StatusCode> {
    let mut rb = Rigidbody3D::default()
        .with_freeze_rotation(acacia_core::BVec3::new(
            ffi.freeze_rotation.x != 0,
            ffi.freeze_rotation.y != 0,
            ffi.freeze_rotation.z != 0,
        ))
        .with_freeze_position(acacia_core::BVec3::new(
            ffi.freeze_position.x != 0,
            ffi.freeze_position.y != 0,
            ffi.freeze_position.z != 0,
        ))
        .with_body_type(body_type_from_ffi(ffi.body_type)?)
        .with_ccd_enabled(ffi.ccd_enabled != 0);
    rb.set_gravity_scale(require_non_negative(ffi.gravity_scale, "rigidbody gravity scale")?);
    rb.set_linear_damping(require_non_negative(ffi.linear_damping, "rigidbody linear damping")?);
    rb.set_angular_damping(require_non_negative(ffi.angular_damping, "rigidbody angular damping")?);
    let mass_override = if ffi.has_mass_override != 0 {
        Some(require_positive(ffi.mass_override, "rigidbody mass override")?)
    } else {
        None
    };
    rb.set_mass_override(mass_override);
    Ok(rb)
}

// --- BVec3 ---

impl From<acacia_core::BVec3> for FfiBVec3 {
    fn from(v: acacia_core::BVec3) -> Self {
        FfiBVec3 {
            x: v.x as u8,
            y: v.y as u8,
            z: v.z as u8,
        }
    }
}

impl From<FfiBVec3> for acacia_core::BVec3 {
    fn from(v: FfiBVec3) -> Self {
        acacia_core::BVec3::new(v.x != 0, v.y != 0, v.z != 0)
    }
}
