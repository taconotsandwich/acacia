use acacia_scripting_core::*;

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
        rotation: delta.rotation,
    }
}

#[cfg(test)]
mod tests {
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
}
