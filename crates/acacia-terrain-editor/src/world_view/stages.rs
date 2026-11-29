//! The plugins the acacia-terrain2d package adds to the World View's app.

use acacia_editor_host::world_view::stages::{WORLD_VIEW_APP_STAGES, WorldViewStage};

#[linkme::distributed_slice(WORLD_VIEW_APP_STAGES)]
static TERRAIN2D_APP: WorldViewStage = WorldViewStage {
    package: "acacia-terrain2d",
    order: 33,
    apply: |app| {
        app.add_plugin(acacia_terrain::terrain2d::TerrainPlugin2D);
        app.add_plugin(acacia_terrain::terrain2d::TerrainRenderPlugin2D);
    },
};
