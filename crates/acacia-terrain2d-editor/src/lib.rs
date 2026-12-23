#![forbid(unsafe_code)]

#[cfg(feature = "host")]
mod host;
pub mod routes;
#[cfg(feature = "plugin")]
pub mod shape_tool;
#[cfg(feature = "host")]
mod spline;
#[cfg(feature = "host")]
mod terrain;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(feature = "plugin")]
acacia_editor_rs::package_asset!("PointOverlay.html");

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "routes")]
    routes::register(_registry);
    #[cfg(feature = "host")]
    host::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}
