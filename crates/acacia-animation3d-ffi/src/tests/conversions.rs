use super::*;

#[test]
fn root_motion_mode_round_trip() {
    use acacia_animation3d::root_motion::RootMotionMode;
    for mode in [
        RootMotionMode::None,
        RootMotionMode::Transform,
        RootMotionMode::Physics,
        RootMotionMode::Script,
    ] {
        let ffi = root_motion_mode_to_ffi(mode);
        let back = root_motion_mode_from_ffi(ffi);
        assert_eq!(mode, back);
    }
}

#[test]
fn animation_structs_match_the_managed_abi_including_nested_quaternions() {
    use crate::ffi_types::FfiRagdollBoneBinding;
    use crate::ffi_types::FfiRootMotionDelta;
    assert_eq!(std::mem::size_of::<FfiRootMotionDelta>(), 28);
    assert_eq!(std::mem::offset_of!(FfiRootMotionDelta, rotation), 12);
    assert_eq!(std::mem::size_of::<FfiRagdollBoneBinding>(), 48);
    assert_eq!(std::mem::offset_of!(FfiRagdollBoneBinding, body), 0);
    assert_eq!(std::mem::offset_of!(FfiRagdollBoneBinding, bone_index), 8);
    assert_eq!(std::mem::offset_of!(FfiRagdollBoneBinding, offset_position), 12);
    assert_eq!(std::mem::offset_of!(FfiRagdollBoneBinding, offset_rotation), 24);
    assert_eq!(std::mem::offset_of!(FfiRagdollBoneBinding, physics_weight), 40);
    let rotation = glam::Quat::from_rotation_y(0.7);
    let ffi = root_motion_delta_to_ffi(acacia_animation3d::root_motion::RootMotionDelta {
        translation: glam::Vec3::new(1.0, 2.0, 3.0),
        rotation,
    });
    assert_eq!(glam::Quat::from(ffi.rotation), rotation);
    assert_eq!(ffi.translation, glam::Vec3::new(1.0, 2.0, 3.0));
}
