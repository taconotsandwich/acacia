//! The plugins the `acacia-terrain3d` package adds to the World View's app.

use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

/// 3D terrain component, streaming, asset loaders, and GPU render features.
const TERRAIN3D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: crate::PACKAGE,
    order: 75,
    apply: |app| {
        app.add_plugin(acacia_terrain::TerrainPlugin3D);
        app.add_plugin(acacia_terrain::TerrainRenderPlugin3D);
    },
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TERRAIN3D_APP);
}
