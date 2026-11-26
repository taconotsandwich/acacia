use crate::ffi_types::FfiBVec3;
use crate::ffi_types::FfiBodyType3D;
use crate::ffi_types::FfiRigidbody3D;
use acacia_physics3d::{BodyType3D, Rigidbody3D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::*;

pub fn body_type_to_ffi(bt: BodyType3D) -> FfiBodyType3D {
    match bt {
        BodyType3D::Dynamic => FfiBodyType3D::DYNAMIC,
        BodyType3D::Kinematic => FfiBodyType3D::KINEMATIC,
        BodyType3D::Static => FfiBodyType3D::STATIC,
    }
}

fn invalid_conversion<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_conversion(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_conversion(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

pub fn body_type_from_ffi(bt: FfiBodyType3D) -> Result<BodyType3D, StatusCode> {
    match bt {
        FfiBodyType3D::DYNAMIC => Ok(BodyType3D::Dynamic),
        FfiBodyType3D::KINEMATIC => Ok(BodyType3D::Kinematic),
        FfiBodyType3D::STATIC => Ok(BodyType3D::Static),
        _ => invalid_conversion("invalid BodyType3D"),
    }
}

pub fn rigidbody_to_ffi(rb: Rigidbody3D) -> FfiRigidbody3D {
    let (has_mass_override, mass_override) = match rb.mass_override {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody3D {
        gravity_scale: rb.gravity_scale,
        linear_damping: rb.linear_damping,
        angular_damping: rb.angular_damping,
        mass_override,
        freeze_rotation: FfiBVec3 {
            x: rb.freeze_rotation.x as u8,
            y: rb.freeze_rotation.y as u8,
            z: rb.freeze_rotation.z as u8,
        },
        freeze_position: FfiBVec3 {
            x: rb.freeze_position.x as u8,
            y: rb.freeze_position.y as u8,
            z: rb.freeze_position.z as u8,
        },
        body_type: body_type_to_ffi(rb.body_type),
        ccd_enabled: rb.ccd_enabled as u8,
        has_mass_override,
    }
}

pub fn rigidbody_from_ffi(ffi: FfiRigidbody3D) -> Result<Rigidbody3D, StatusCode> {
    Ok(Rigidbody3D {
        gravity_scale: require_non_negative(ffi.gravity_scale, "rigidbody gravity scale")?,
        linear_damping: require_non_negative(ffi.linear_damping, "rigidbody linear damping")?,
        angular_damping: require_non_negative(ffi.angular_damping, "rigidbody angular damping")?,
        mass_override: if ffi.has_mass_override != 0 {
            Some(require_positive(
                ffi.mass_override,
                "rigidbody mass override",
            )?)
        } else {
            None
        },
        freeze_rotation: glam::BVec3::new(
            ffi.freeze_rotation.x != 0,
            ffi.freeze_rotation.y != 0,
            ffi.freeze_rotation.z != 0,
        ),
        freeze_position: glam::BVec3::new(
            ffi.freeze_position.x != 0,
            ffi.freeze_position.y != 0,
            ffi.freeze_position.z != 0,
        ),
        body_type: body_type_from_ffi(ffi.body_type)?,
        ccd_enabled: ffi.ccd_enabled != 0,
    })
}

// --- BVec3 ---

impl From<glam::BVec3> for FfiBVec3 {
    fn from(v: glam::BVec3) -> Self {
        FfiBVec3 {
            x: v.x as u8,
            y: v.y as u8,
            z: v.z as u8,
        }
    }
}

impl From<FfiBVec3> for glam::BVec3 {
    fn from(v: FfiBVec3) -> Self {
        glam::BVec3::new(v.x != 0, v.y != 0, v.z != 0)
    }
}
