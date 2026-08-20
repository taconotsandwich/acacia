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

#[test]
fn ffi_light2d_size_align() {
    assert_eq!(mem::size_of::<FfiLight2D>(), 40);
    assert_eq!(mem::align_of::<FfiLight2D>(), 4);
}

#[test]
fn ffi_light2d_enabled_offset() {
    use std::ptr;
    let base = ptr::null::<FfiLight2D>() as usize;
    let enabled_offset = unsafe {
        let s = ptr::null::<FfiLight2D>();
        ptr::addr_of!((*s).enabled) as usize
    };
    assert_eq!(enabled_offset - base, 36);
}

#[test]
fn ffi_light2d_type_discriminants() {
    assert_eq!(FfiLightType2D::POINT, FfiLightType2D(0));
    assert_eq!(FfiLightType2D::DIRECTIONAL, FfiLightType2D(1));
    assert_eq!(FfiLightType2D::AMBIENT, FfiLightType2D(2));
}

#[test]
fn ffi_action_phase_size() {
    assert_eq!(mem::size_of::<FfiActionPhase>(), 1);
}

#[test]
fn ffi_gamepad_model_size() {
    assert_eq!(mem::size_of::<FfiGamepadModel>(), 1);
}

#[test]
fn ffi_action_event_size() {
    assert_eq!(mem::size_of::<FfiActionEvent>(), 88);
    assert_eq!(mem::align_of::<FfiActionEvent>(), 8);
}

#[test]
fn ffi_intent_entry_size() {
    assert_eq!(mem::size_of::<FfiIntentEntry>(), 96);
    assert_eq!(mem::align_of::<FfiIntentEntry>(), 8);
}

#[test]
fn ffi_body_type_sizes() {
    assert_eq!(mem::size_of::<FfiBodyType2D>(), 1);
    assert_eq!(mem::size_of::<FfiBodyType3D>(), 1);
}

#[test]
fn ffi_bvec3_size() {
    assert_eq!(mem::size_of::<FfiBVec3>(), 3);
}

#[test]
fn ffi_rigidbody_size() {
    assert_eq!(mem::size_of::<FfiRigidbody3D>(), 28);
    assert_eq!(mem::align_of::<FfiRigidbody3D>(), 4);
}
