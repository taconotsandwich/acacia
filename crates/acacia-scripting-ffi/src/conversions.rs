#[cfg(feature = "acacia-animation3d")]
mod animation;
#[cfg(feature = "acacia-input")]
mod input;

#[cfg(feature = "acacia-animation3d")]
pub use animation::{root_motion_delta_to_ffi, root_motion_mode_from_ffi, root_motion_mode_to_ffi};
#[cfg(feature = "acacia-input")]
pub(crate) use input::action_value_to_ffi_parts;
#[cfg(feature = "acacia-input")]
pub use input::{
    action_phase_from_ffi, action_phase_to_ffi, gamepad_model_from_ffi, gamepad_model_to_ffi,
    intent_to_ffi_entry, intent_to_ffi_event,
};

#[cfg(test)]
#[path = "tests/conversions/mod.rs"]
mod tests;
