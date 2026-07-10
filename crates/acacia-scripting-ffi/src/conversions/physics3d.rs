use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::*;

pub fn body_type_to_ffi(bt: acacia_physics3d::BodyType) -> FfiBodyType {
    match bt {
        acacia_physics3d::BodyType::Dynamic => FfiBodyType::DYNAMIC,
        acacia_physics3d::BodyType::Kinematic => FfiBodyType::KINEMATIC,
        acacia_physics3d::BodyType::Static => FfiBodyType::STATIC,
    }
}

fn invalid_conversion<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

#[cfg(feature = "acacia-physics3d")]
fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_conversion(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

#[cfg(feature = "acacia-physics3d")]
fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_conversion(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

pub fn body_type_from_ffi(bt: FfiBodyType) -> Result<acacia_physics3d::BodyType, StatusCode> {
    match bt {
        FfiBodyType::DYNAMIC => Ok(acacia_physics3d::BodyType::Dynamic),
        FfiBodyType::KINEMATIC => Ok(acacia_physics3d::BodyType::Kinematic),
        FfiBodyType::STATIC => Ok(acacia_physics3d::BodyType::Static),
        _ => invalid_conversion("invalid BodyType"),
    }
}

#[cfg(feature = "acacia-physics3d")]
pub fn rigidbody_to_ffi(rb: acacia_physics3d::Rigidbody3D) -> FfiRigidbody3D {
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

#[cfg(feature = "acacia-physics3d")]
pub fn rigidbody_from_ffi(
    ffi: FfiRigidbody3D,
) -> Result<acacia_physics3d::Rigidbody3D, StatusCode> {
    Ok(acacia_physics3d::Rigidbody3D {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_type_round_trip() {
        for bt in [
            acacia_physics3d::BodyType::Dynamic,
            acacia_physics3d::BodyType::Kinematic,
            acacia_physics3d::BodyType::Static,
        ] {
            let ffi = body_type_to_ffi(bt);
            let back = body_type_from_ffi(ffi).unwrap();
            assert_eq!(bt, back);
        }
    }

    #[test]
    fn body_type_rejects_invalid_ffi_value() {
        assert_eq!(
            body_type_from_ffi(FfiBodyType(255)).unwrap_err(),
            StatusCode::InvalidArgument
        );
    }

    #[test]
    #[cfg(feature = "acacia-physics3d")]
    fn rigidbody_round_trip() {
        let rb = acacia_physics3d::Rigidbody3D {
            body_type: acacia_physics3d::BodyType::Kinematic,
            gravity_scale: 2.5,
            linear_damping: 0.1,
            angular_damping: 0.05,
            freeze_rotation: glam::BVec3::new(true, false, true),
            freeze_position: glam::BVec3::new(false, true, false),
            ccd_enabled: true,
            mass_override: Some(42.0),
        };
        let ffi = rigidbody_to_ffi(rb);
        let back = rigidbody_from_ffi(ffi).unwrap();
        assert_eq!(rb, back);
    }

    #[test]
    #[cfg(feature = "acacia-physics3d")]
    fn rigidbody_no_mass_override_round_trip() {
        let rb = acacia_physics3d::Rigidbody3D {
            mass_override: None,
            ..Default::default()
        };
        let ffi = rigidbody_to_ffi(rb);
        assert_eq!(ffi.has_mass_override, 0);
        let back = rigidbody_from_ffi(ffi).unwrap();
        assert_eq!(back.mass_override, None);
    }

    #[test]
    #[cfg(feature = "acacia-physics3d")]
    fn rigidbody_rejects_invalid_ffi_values() {
        let mut ffi = rigidbody_to_ffi(acacia_physics3d::Rigidbody3D::default());
        ffi.gravity_scale = f32::NAN;
        assert_eq!(
            rigidbody_from_ffi(ffi).unwrap_err(),
            StatusCode::InvalidArgument
        );

        ffi = rigidbody_to_ffi(acacia_physics3d::Rigidbody3D::default());
        ffi.has_mass_override = 1;
        ffi.mass_override = 0.0;
        assert_eq!(
            rigidbody_from_ffi(ffi).unwrap_err(),
            StatusCode::InvalidArgument
        );

        ffi = rigidbody_to_ffi(acacia_physics3d::Rigidbody3D::default());
        ffi.body_type = FfiBodyType(255);
        assert_eq!(
            rigidbody_from_ffi(ffi).unwrap_err(),
            StatusCode::InvalidArgument
        );
    }
}
