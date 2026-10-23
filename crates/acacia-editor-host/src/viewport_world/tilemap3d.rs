use acacia_app::App;

/// The 3D tilemap component, its cell hydration and its chunk batches.
pub fn add_plugins(app: &mut App) {
    // A tileset's meshes load through the asset server. The viewport
    // hydrates MeshFilter3D meshes itself and registers no mesh loader.
    app.add_plugin(acacia_mesh::MeshPlugin);
    app.add_plugin(acacia_tilemap::tilemap3d::TilemapPlugin3D);
    app.add_plugin(acacia_tilemap::tilemap3d::TilemapRenderPlugin3D);
}
