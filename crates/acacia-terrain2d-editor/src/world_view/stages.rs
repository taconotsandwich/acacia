//! The plugins the acacia-terrain2d package adds to the World View's app.

use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

const TERRAIN2D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-terrain2d",
    order: 33,
    apply: |app| {
        app.add_plugin(acacia_terrain::terrain2d::TerrainPlugin2D);
        app.add_plugin(acacia_terrain::terrain2d::TerrainRenderPlugin2D);
    },
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TERRAIN2D_APP);
}
