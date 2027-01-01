use super::*;
use acacia_core::Vector3;

#[test]
fn animation_structs_match_the_managed_abi_including_nested_quaternions() {
    use crate::ffi_types::FfiRootMotionDelta;
    assert_eq!(std::mem::size_of::<FfiRootMotionDelta>(), 28);
    assert_eq!(std::mem::offset_of!(FfiRootMotionDelta, rotation), 12);
    let rotation = glam::Quat::from_rotation_y(0.7);
    let ffi = root_motion_delta_to_ffi(acacia_animation3d::root_motion::RootMotionDelta {
        translation: glam::Vec3::new(1.0, 2.0, 3.0),
        rotation,
    });
    assert_eq!(glam::Quat::from(ffi.rotation), rotation);
    assert_eq!(ffi.translation, Vector3::new(1.0, 2.0, 3.0));
}
