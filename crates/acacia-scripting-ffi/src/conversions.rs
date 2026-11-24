#[cfg(feature = "acacia-animation3d")]
mod animation;

#[cfg(feature = "acacia-animation3d")]
pub use animation::{root_motion_delta_to_ffi, root_motion_mode_from_ffi, root_motion_mode_to_ffi};
