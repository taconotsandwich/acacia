pub(super) fn loaded_mesh_handle(index_count: usize) -> acacia_loader::Handle<acacia_mesh::Mesh> {
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_mesh::engine::{MeshData, mesh_from_data};

    let mesh = mesh_from_data(MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        indices: vec![0; index_count],
        ..Default::default()
    });
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}
