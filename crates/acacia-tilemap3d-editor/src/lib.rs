//! The acacia-tilemap3d package's editor: its 3D tilemap dimension handler,
//! model-to-tileset route, 3D brush transform state, and what 3D tilemaps add
//! to the World View, built over `acacia-tilemap-editor`.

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
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_tilemap_editor::register(registry);
        register(registry);
    });
}
