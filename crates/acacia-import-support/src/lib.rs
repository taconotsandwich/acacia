#![forbid(unsafe_code)]

#[cfg(feature = "texture")]
pub mod compression;
#[cfg(feature = "sprite")]
pub mod sprite_emit;
pub mod sprite_settings;
#[cfg(feature = "sprite")]
pub mod sprite_slicing;
pub mod terrain_settings;
