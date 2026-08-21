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
