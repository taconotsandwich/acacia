//! Rust script extensions for the 2D rendering package.

#![forbid(unsafe_code)]

mod camera2d_ext;
pub mod engine;
pub mod script;

pub use camera2d_ext::{Camera2DError, Camera2DScriptExt};
