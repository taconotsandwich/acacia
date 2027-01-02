//! Shared C ABI exports and FFI helpers for 2D and 3D animation.

pub mod checkpoints;
pub mod conversions;
pub mod parameter_access;
mod parameter_names;
pub mod refusal;
mod registration;

pub use checkpoints::{
    acacia_animation_checkpoint_release, acacia_animation_checkpoint_restore, acacia_animation_checkpoint_status,
};
pub use parameter_names::acacia_animation_intern_parameter_name;
pub use registration::register;

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-animation-ffi",
    exports: [
        acacia_animation_checkpoint_status,
        acacia_animation_checkpoint_restore,
        acacia_animation_checkpoint_release,
        acacia_animation_intern_parameter_name,
    ],
}

pub mod ffi_types {
    include!("ffi_types_animation.rs");
}

#[cfg(test)]
mod tests;
