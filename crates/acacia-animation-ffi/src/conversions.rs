use crate::ffi_types::FfiRootMotionMode;
use acacia_animation_core::RootMotionMode;

pub fn root_motion_mode_to_ffi(mode: RootMotionMode) -> FfiRootMotionMode {
    match mode {
        RootMotionMode::None => FfiRootMotionMode::NONE,
        RootMotionMode::Transform => FfiRootMotionMode::TRANSFORM,
        RootMotionMode::Physics => FfiRootMotionMode::PHYSICS,
        RootMotionMode::Script => FfiRootMotionMode::SCRIPT,
    }
}

pub fn root_motion_mode_from_ffi(mode: FfiRootMotionMode) -> RootMotionMode {
    match mode {
        FfiRootMotionMode::TRANSFORM => RootMotionMode::Transform,
        FfiRootMotionMode::PHYSICS => RootMotionMode::Physics,
        FfiRootMotionMode::SCRIPT => RootMotionMode::Script,
        _ => RootMotionMode::None,
    }
}
