use super::*;
use std::mem;

#[test]
fn ffi_entity_size_align() {
    assert_eq!(mem::size_of::<FfiEntity>(), 8);
    assert_eq!(mem::align_of::<FfiEntity>(), 8);
}

#[test]
fn ffi_vec2_size_align() {
    assert_eq!(mem::size_of::<FfiVec2>(), 8);
    assert_eq!(mem::align_of::<FfiVec2>(), 4);
}

#[test]
fn ffi_vec3_size_align() {
    assert_eq!(mem::size_of::<FfiVec3>(), 12);
    assert_eq!(mem::align_of::<FfiVec3>(), 4);
}

#[test]
fn ffi_quat_size_align() {
    assert_eq!(mem::size_of::<FfiQuat>(), 16);
    assert_eq!(mem::align_of::<FfiQuat>(), 4);
}

#[test]
fn ffi_transform_size() {
    assert_eq!(mem::size_of::<FfiTransform3D>(), 40);
    assert_eq!(mem::align_of::<FfiTransform3D>(), 4);
}

#[test]
fn ffi_component_type_id_size() {
    assert_eq!(
        mem::size_of::<FfiComponentTypeId>(),
        mem::size_of::<usize>()
    );
}

#[test]
fn ffi_script_type_id_size() {
    assert_eq!(mem::size_of::<FfiScriptTypeId>(), 8);
}

#[test]
fn ffi_gc_handle_size() {
    assert_eq!(mem::size_of::<FfiGCHandle>(), 8);
}

#[test]
fn ffi_bool_size() {
    assert_eq!(mem::size_of::<FfiBool>(), 1);
}

#[test]
fn ffi_bool_true_false() {
    assert!(bool::from(FfiBool::TRUE));
    assert!(!bool::from(FfiBool::FALSE));
}

#[test]
fn ffi_bool_from_bool() {
    assert_eq!(FfiBool::from(true), FfiBool::TRUE);
    assert_eq!(FfiBool::from(false), FfiBool::FALSE);
}

#[test]
fn ffi_bool_nonzero_is_true() {
    assert!(bool::from(FfiBool(42)));
    assert!(bool::from(FfiBool(255)));
}
