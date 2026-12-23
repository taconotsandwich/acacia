use crate::ffi_types::{
    FfiBVec2, FfiColliderProps2D, FfiColliderShape2D, FfiJoint2D, FfiPhysicsQuery2DFfi, FfiRaycastHit2DFfi,
    FfiRigidbody2D,
};
use acacia_scripting_core::FfiBodyType;
use std::mem;

#[test]
fn ffi_body_type_sizes() {
    assert_eq!(mem::size_of::<FfiBodyType>(), 1);
    assert_eq!(mem::size_of::<FfiBVec2>(), 2);
    assert_eq!(mem::size_of::<FfiRigidbody2D>(), 28);
    assert_eq!(mem::align_of::<FfiRigidbody2D>(), 4);
    assert_eq!(mem::size_of::<FfiColliderProps2D>(), 36);
    assert_eq!(mem::size_of::<FfiColliderShape2D>(), 20);
    assert_eq!(mem::size_of::<FfiJoint2D>(), 96);
    assert_eq!(mem::size_of::<FfiPhysicsQuery2DFfi>(), 16);
    assert_eq!(mem::size_of::<FfiRaycastHit2DFfi>(), 32);
}
