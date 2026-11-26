//! Round-trip tests for the `Rigidbody3D` <-> `FfiRigidbody3D` conversions the
//! rigidbody entry points read and write through.

use acacia_physics3d::{BodyType3D, Rigidbody3D};
use acacia_physics3d_ffi::conversions::{
    body_type_from_ffi, body_type_to_ffi, rigidbody_from_ffi, rigidbody_to_ffi,
};
use acacia_physics3d_ffi::ffi_types::FfiBodyType3D;
use acacia_scripting_core::StatusCode;

#[test]
fn body_type_round_trip() {
    for bt in [
        BodyType3D::Dynamic,
        BodyType3D::Kinematic,
        BodyType3D::Static,
    ] {
        let ffi = body_type_to_ffi(bt);
        let back = body_type_from_ffi(ffi).unwrap();
        assert_eq!(bt, back);
    }
}

#[test]
fn body_type_rejects_invalid_ffi_value() {
    assert_eq!(
        body_type_from_ffi(FfiBodyType3D(255)).unwrap_err(),
        StatusCode::InvalidArgument
    );
}

#[test]
fn rigidbody_round_trip() {
    let rb = Rigidbody3D {
        body_type: BodyType3D::Kinematic,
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
fn rigidbody_no_mass_override_round_trip() {
    let rb = Rigidbody3D {
        mass_override: None,
        ..Default::default()
    };
    let ffi = rigidbody_to_ffi(rb);
    assert_eq!(ffi.has_mass_override, 0);
    let back = rigidbody_from_ffi(ffi).unwrap();
    assert_eq!(back.mass_override, None);
}

#[test]
fn rigidbody_rejects_invalid_ffi_values() {
    let mut ffi = rigidbody_to_ffi(Rigidbody3D::default());
    ffi.gravity_scale = f32::NAN;
    assert_eq!(
        rigidbody_from_ffi(ffi).unwrap_err(),
        StatusCode::InvalidArgument
    );

    ffi = rigidbody_to_ffi(Rigidbody3D::default());
    ffi.has_mass_override = 1;
    ffi.mass_override = 0.0;
    assert_eq!(
        rigidbody_from_ffi(ffi).unwrap_err(),
        StatusCode::InvalidArgument
    );

    ffi = rigidbody_to_ffi(Rigidbody3D::default());
    ffi.body_type = FfiBodyType3D(255);
    assert_eq!(
        rigidbody_from_ffi(ffi).unwrap_err(),
        StatusCode::InvalidArgument
    );
}
