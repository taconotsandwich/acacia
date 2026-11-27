use crate::ffi_types::FfiRootMotionDelta;
use crate::ffi_types::FfiRootMotionMode;

pub fn root_motion_mode_to_ffi(
    mode: acacia_animation3d::root_motion::RootMotionMode,
) -> FfiRootMotionMode {
    match mode {
        acacia_animation3d::root_motion::RootMotionMode::None => FfiRootMotionMode::NONE,
        acacia_animation3d::root_motion::RootMotionMode::Transform => FfiRootMotionMode::TRANSFORM,
        acacia_animation3d::root_motion::RootMotionMode::Physics => FfiRootMotionMode::PHYSICS,
        acacia_animation3d::root_motion::RootMotionMode::Script => FfiRootMotionMode::SCRIPT,
    }
}

pub fn root_motion_mode_from_ffi(
    mode: FfiRootMotionMode,
) -> acacia_animation3d::root_motion::RootMotionMode {
    match mode {
        FfiRootMotionMode::TRANSFORM => acacia_animation3d::root_motion::RootMotionMode::Transform,
        FfiRootMotionMode::PHYSICS => acacia_animation3d::root_motion::RootMotionMode::Physics,
        FfiRootMotionMode::SCRIPT => acacia_animation3d::root_motion::RootMotionMode::Script,
        _ => acacia_animation3d::root_motion::RootMotionMode::None,
    }
}

pub fn root_motion_delta_to_ffi(
    delta: acacia_animation3d::root_motion::RootMotionDelta,
) -> FfiRootMotionDelta {
    FfiRootMotionDelta {
        translation: delta.translation,
        rotation: delta.rotation.into(),
    }
}

#[cfg(test)]
#[path = "tests/conversions.rs"]
mod tests;
