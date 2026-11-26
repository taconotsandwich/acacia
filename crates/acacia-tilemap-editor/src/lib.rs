#![forbid(unsafe_code)]

#[cfg(feature = "plugin")]
pub mod brush;
#[cfg(feature = "host")]
mod host;
pub mod routes;
#[cfg(feature = "host")]
mod tile_data;

#[cfg(feature = "plugin")]
acacia_editor_rs::package_asset!("Palette.html");
