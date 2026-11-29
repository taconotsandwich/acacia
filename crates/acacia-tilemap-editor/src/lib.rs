//! The acacia-tilemap3d package's editor: its routes and their handlers, the
//! brush facade and palette, and what 3D tilemaps add to the World View,
//! registering with the editor's host rather than the host knowing 3D
//! tilemaps.

#![forbid(unsafe_code)]

#[cfg(feature = "plugin")]
pub mod brush;
#[cfg(feature = "host")]
mod host;
pub mod routes;
#[cfg(feature = "host")]
mod tile_data;
#[cfg(all(feature = "host", feature = "world-view"))]
mod tileset_from_model;
#[cfg(feature = "host")]
mod tileset_tiles;
#[cfg(feature = "world-view")]
mod world_view;

#[cfg(feature = "plugin")]
acacia_editor_rs::package_asset!("Palette.html");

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
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
