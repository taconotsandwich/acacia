//! The plugins the acacia-tilemap package adds to the World View's app.

use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static TILEMAP_APP: WorldViewStage = WorldViewStage {
    package: "acacia-tilemap",
    order: 60,
    apply: |app| {
        app.add_plugin(acacia_tilemap::TilemapPlugin);
        app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    },
};
