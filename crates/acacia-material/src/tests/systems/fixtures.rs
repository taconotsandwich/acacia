pub(super) fn loaded_mesh_handle(index_count: usize) -> acacia_loader::Handle<acacia_mesh::Mesh> {
    use acacia_mesh::engine::{MeshData, mesh_from_data};

    loaded_handle(mesh_from_data(MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        indices: vec![0; index_count],
        ..Default::default()
    }))
}

/// A handle to `mesh`, loaded.
pub(super) fn loaded_handle(mesh: acacia_mesh::Mesh) -> acacia_loader::Handle<acacia_mesh::Mesh> {
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}
