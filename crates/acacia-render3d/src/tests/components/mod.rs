use super::*;
use acacia_mesh::BoundingBox;

fn mesh_handle_with_indices(index_count: usize) -> Handle<Mesh> {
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

#[test]
fn lod_mesh_selects_indexed_lod_when_in_range() {
    let filter = MeshFilter3D {
        mesh: mesh_handle_with_indices(3),
        lod_meshes: vec![
            mesh_handle_with_indices(30),
            mesh_handle_with_indices(60),
            mesh_handle_with_indices(90),
        ],
    };
    assert_eq!(filter.lod_mesh(0).get().unwrap().index_count(), 30);
    assert_eq!(filter.lod_mesh(1).get().unwrap().index_count(), 60);
    assert_eq!(filter.lod_mesh(2).get().unwrap().index_count(), 90);
}

#[test]
fn lod_mesh_falls_back_to_primary_when_empty() {
    let filter = MeshFilter3D {
        mesh: mesh_handle_with_indices(3),
        lod_meshes: Vec::new(),
    };
    assert_eq!(filter.lod_mesh(0).get().unwrap().index_count(), 3);
    assert_eq!(filter.lod_mesh(5).get().unwrap().index_count(), 3);
}

#[test]
fn lod_mesh_falls_back_to_primary_when_out_of_range() {
    let filter = MeshFilter3D {
        mesh: mesh_handle_with_indices(3),
        lod_meshes: vec![mesh_handle_with_indices(30)],
    };
    assert_eq!(filter.lod_mesh(0).get().unwrap().index_count(), 30);
    assert_eq!(filter.lod_mesh(1).get().unwrap().index_count(), 3);
}

#[test]
fn component_names_match_3d_public_api() {
    assert_eq!(MeshFilter3D::name(), "MeshFilter3D");
    assert_eq!(MeshRenderer3D::name(), "MeshRenderer3D");
    assert_eq!(BillboardRenderer::name(), "BillboardRenderer");
}

#[test]
fn billboard_indices_expand_per_quad() {
    assert_eq!(
        billboard_indices(2),
        vec![0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4]
    );
}
