pub(super) fn loaded_mesh_handle(index_count: usize) -> acacia_loader::Handle<acacia_mesh::Mesh> {
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_mesh::{BoundingBox, Mesh, VertexFormat};

    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0; index_count],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [0.0, 0.0, 0.0],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(mesh);
    handle
}
