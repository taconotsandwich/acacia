use super::*;
use acacia_core::Aabb3D;
use acacia_mesh::MeshVertexAttributes;

fn mesh(vertex_count: usize, indices: Vec<u32>) -> Mesh {
    Mesh {
        positions: vec![[0.0; 3]; vertex_count],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: Aabb3D::ZERO,
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    }
}

#[test]
fn indexed_topology_skips_out_of_range_and_partial_triangles() {
    let topology = MeshTopology::new(&mesh(4, vec![0, 1, 2, 0, 1, 9, 2, 1, 3, 0, 1])).unwrap();
    assert_eq!(topology.triangle_offset, 11);
    assert_eq!(
        topology.words,
        [
            0, 1, 3, 5, 6, // ranges
            0, 0, 1, 0, 1, 1, // incident triangles
            0, 1, 2, 2, 1, 3, // corners
        ]
    );
}

#[test]
fn unindexed_topology_reads_consecutive_triples() {
    let topology = MeshTopology::new(&mesh(7, Vec::new())).unwrap();
    assert_eq!(topology.triangle_offset, 14);
    assert_eq!(
        topology.words,
        [
            0, 1, 2, 3, 4, 5, 6, 6, // ranges
            0, 0, 0, 1, 1, 1, // incident triangles
            0, 1, 2, 3, 4, 5, // corners
        ]
    );
}

/// The CPU generators add a face once per corner, so a repeated corner
/// lists its triangle twice.
#[test]
fn repeated_corners_reference_their_triangle_per_corner() {
    let topology = MeshTopology::new(&mesh(2, vec![0, 0, 1])).unwrap();
    assert_eq!(topology.triangle_offset, 6);
    assert_eq!(topology.words, [0, 2, 3, 0, 0, 0, 0, 0, 1]);
}

#[test]
fn surface_frame_params_match_the_shader_uniform() {
    assert_eq!(size_of::<SurfaceFrameParams>(), 32);
}

#[test]
fn indexed_topology_skips_corner_equal_to_vertex_count() {
    let topology = MeshTopology::new(&mesh(3, vec![0, 1, 2, 0, 1, 3])).unwrap();
    assert_eq!(topology.triangle_offset, 7);
    assert_eq!(topology.words, [0, 1, 2, 3, 0, 0, 0, 0, 1, 2]);
}

#[test]
fn unindexed_topology_with_under_three_vertices_has_no_triangles() {
    let topology = MeshTopology::new(&mesh(2, Vec::new())).unwrap();
    assert_eq!(topology.triangle_offset, 3);
    assert_eq!(topology.words, [0, 0, 0]);
}
