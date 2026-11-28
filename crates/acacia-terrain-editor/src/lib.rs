#![forbid(unsafe_code)]

#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
mod outline;
pub mod routes;
#[cfg(feature = "plugin")]
pub mod shape_tool;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(feature = "plugin")]
acacia_editor_rs::package_asset!("PointOverlay.html");
