//! The plugins the acacia-tilemap3d package adds to the World View's app.

use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};

/// The 3D tilemap component, its cell hydration and its chunk batches.
const TILEMAP3D_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-tilemap3d",
    order: 70,
    apply: |app| {
        // A tileset's meshes load through the asset server. The viewport
        // hydrates MeshFilter3D meshes itself and registers no mesh loader.
        app.add_plugin(acacia_mesh::MeshPlugin);
        app.add_plugin(acacia_tilemap::tilemap3d::TilemapPlugin3D);
        app.add_plugin(acacia_tilemap::tilemap3d::TilemapRenderPlugin3D);
    },
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILEMAP3D_APP);
}
