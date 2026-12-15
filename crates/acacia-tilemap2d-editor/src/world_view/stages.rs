//! The plugins the acacia-tilemap package adds to the World View's app.

use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

const TILEMAP_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-tilemap",
    order: 60,
    apply: |app| {
        app.add_plugin(acacia_tilemap::TilemapPlugin2D);
        app.add_plugin(acacia_tilemap::TilemapRenderPlugin2D);
    },
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILEMAP_APP);
}
