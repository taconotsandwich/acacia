//! Round-trip tests for the `Rigidbody3D` <-> `FfiRigidbody3D` conversions the
//! rigidbody entry points read and write through.

use acacia_core::BodyType;
use acacia_physics3d::Rigidbody3D;
use acacia_physics3d_ffi::conversions::{body_type_from_ffi, body_type_to_ffi, rigidbody_from_ffi, rigidbody_to_ffi};
use acacia_scripting_core::{FfiBodyType, StatusCode};

#[test]
fn body_type_round_trip() {
    for bt in [BodyType::Dynamic, BodyType::Kinematic, BodyType::Static] {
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
fn rigidbody_round_trip() {
    let rb = Rigidbody3D::default()
        .with_body_type(BodyType::Kinematic)
        .with_gravity_scale(2.5)
        .unwrap()
        .with_linear_damping(0.1)
        .unwrap()
        .with_angular_damping(0.05)
        .unwrap()
        .with_freeze_rotation(acacia_core::BVec3::new(true, false, true))
        .with_freeze_position(acacia_core::BVec3::new(false, true, false))
        .with_ccd_enabled(true)
        .with_mass_override(Some(42.0))
        .unwrap();
    let ffi = rigidbody_to_ffi(rb);
    let back = rigidbody_from_ffi(ffi).unwrap();
    assert_eq!(rb, back);
}

#[test]
fn rigidbody_no_mass_override_round_trip() {
    let rb = Rigidbody3D::default().with_mass_override(None).unwrap();
    let ffi = rigidbody_to_ffi(rb);
    assert_eq!(ffi.has_mass_override, 0);
    let back = rigidbody_from_ffi(ffi).unwrap();
    assert_eq!(back.mass_override(), None);
}

#[test]
fn rigidbody_rejects_invalid_ffi_values() {
    let mut ffi = rigidbody_to_ffi(Rigidbody3D::default());
    ffi.gravity_scale = f32::NAN;
    assert_eq!(rigidbody_from_ffi(ffi).unwrap_err(), StatusCode::InvalidArgument);

    ffi = rigidbody_to_ffi(Rigidbody3D::default());
    ffi.has_mass_override = 1;
    ffi.mass_override = 0.0;
    assert_eq!(rigidbody_from_ffi(ffi).unwrap_err(), StatusCode::InvalidArgument);

    ffi = rigidbody_to_ffi(Rigidbody3D::default());
    ffi.body_type = FfiBodyType(255);
    assert_eq!(rigidbody_from_ffi(ffi).unwrap_err(), StatusCode::InvalidArgument);
}
