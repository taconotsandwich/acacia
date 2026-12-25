use crate::ffi_types::FfiRootMotionDelta;

pub fn root_motion_delta_to_ffi(delta: acacia_animation3d::root_motion::RootMotionDelta) -> FfiRootMotionDelta {
    FfiRootMotionDelta {
        translation: delta.translation,
        rotation: delta.rotation.into(),
    }
}

#[cfg(test)]
#[path = "tests/conversions.rs"]
mod tests;
