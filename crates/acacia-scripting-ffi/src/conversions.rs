#[cfg(feature = "acacia-animation3d")]
mod animation;
#[cfg(feature = "acacia-input")]
mod input;
#[cfg(feature = "acacia-physics3d")]
mod physics3d;

#[cfg(feature = "acacia-animation3d")]
pub use animation::{root_motion_delta_to_ffi, root_motion_mode_from_ffi, root_motion_mode_to_ffi};
#[cfg(feature = "acacia-input")]
pub(crate) use input::action_value_to_ffi_parts;
#[cfg(feature = "acacia-input")]
pub use input::{
    action_phase_from_ffi, action_phase_to_ffi, gamepad_model_from_ffi, gamepad_model_to_ffi,
    intent_to_ffi_entry, intent_to_ffi_event,
};
#[cfg(feature = "acacia-physics3d")]
pub use physics3d::{body_type_from_ffi, body_type_to_ffi};
#[cfg(feature = "acacia-physics3d")]
pub use physics3d::{rigidbody_from_ffi, rigidbody_to_ffi};

#[cfg(test)]
mod tests {
    #[test]
    fn conversion_domains_are_split_by_engine_package() {
        let facade = include_str!("conversions.rs");
        let facade_exports = facade.split("#[cfg(test)]").next().unwrap();
        let input = include_str!("conversions/input.rs");
        let physics3d = include_str!("conversions/physics3d.rs");
        let animation = include_str!("conversions/animation.rs");

        for module in ["mod input;", "mod physics3d;", "mod animation;"] {
            assert!(
                facade.contains(module),
                "conversions facade must declare `{module}`"
            );
        }
        for token in [
            "pub fn intent_to_ffi_event",
            "pub fn rigidbody_from_ffi",
            "pub fn root_motion_mode_to_ffi",
        ] {
            assert!(
                !facade_exports.contains(token),
                "conversions facade must not own `{token}`"
            );
        }
        assert!(input.contains("pub fn intent_to_ffi_event"));
        assert!(physics3d.contains("pub fn rigidbody_from_ffi"));
        assert!(animation.contains("pub fn root_motion_mode_to_ffi"));
    }
}
