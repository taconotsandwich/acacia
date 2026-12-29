//! The acacia-tilemap package's editor: 2D brush transform, 2D tile data and
//! tileset handlers for `acacia-tilemap-editor`, and 2D World View hooks.

#![forbid(unsafe_code)]

#[cfg(feature = "plugin")]
pub mod brush;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
mod tile_data;
#[cfg(feature = "host")]
mod tileset_tiles;
#[cfg(feature = "world-view")]
mod world_view;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "host")]
    host::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}
