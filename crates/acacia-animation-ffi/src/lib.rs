//! Shared C ABI exports and FFI helpers for 2D and 3D animation.

pub mod checkpoints;
pub mod conversions;
mod registration;

pub use checkpoints::{
    acacia_animation_checkpoint_release, acacia_animation_checkpoint_restore, acacia_animation_checkpoint_status,
};
pub use registration::register;

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-animation-ffi",
    exports: [
        acacia_animation_checkpoint_status,
        acacia_animation_checkpoint_restore,
        acacia_animation_checkpoint_release,
    ],
}

pub mod ffi_types {
    include!("ffi_types_animation.rs");
}

#[cfg(test)]
mod tests;
