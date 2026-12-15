#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub mod interpolate;
mod shape;
mod value;

pub use interpolate::{
    blend_color, interpolate, lerp_f32, lerp_f64, lerp_length, lerp_vec2, lerp_vec3, lerp_vec4, slerp_quat, step,
};
pub use shape::{Length, LengthUnit, ValueShape};
pub use value::Value;

pub mod script;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
