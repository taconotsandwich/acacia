use crate::ffi_types::{FfiBVec3, FfiRigidbody3D};
use acacia_scripting_core::FfiBodyType;
use std::mem;

#[test]
fn ffi_bvec3_size() {
    assert_eq!(mem::size_of::<FfiBVec3>(), 3);
}

#[test]
fn ffi_rigidbody_size() {
    assert_eq!(mem::size_of::<FfiRigidbody3D>(), 28);
    assert_eq!(mem::align_of::<FfiRigidbody3D>(), 4);
}

#[test]
fn ffi_body_type_sizes() {
    assert_eq!(mem::size_of::<FfiBodyType>(), 1);
}

#[test]
fn bvec3_round_trip() {
    let v = acacia_core::BVec3::new(true, false, true);
    let ffi: FfiBVec3 = v.into();
    assert_eq!(ffi.x, 1);
    assert_eq!(ffi.y, 0);
    assert_eq!(ffi.z, 1);
    let back: acacia_core::BVec3 = ffi.into();
    assert_eq!(v, back);
}
