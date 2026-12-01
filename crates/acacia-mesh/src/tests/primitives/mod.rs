use super::*;

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn signed_volume(mesh: &Mesh) -> f32 {
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triangle| {
            let a = mesh.positions[triangle[0] as usize];
            let b = mesh.positions[triangle[1] as usize];
            let c = mesh.positions[triangle[2] as usize];
            let b_cross_c = cross(b, c);
            (a[0] * b_cross_c[0] + a[1] * b_cross_c[1] + a[2] * b_cross_c[2]) / 6.0
        })
        .sum()
}

fn triangle_normal(mesh: &Mesh, triangle: &[u32]) -> [f32; 3] {
    let a = mesh.positions[triangle[0] as usize];
    let b = mesh.positions[triangle[1] as usize];
    let c = mesh.positions[triangle[2] as usize];
    cross(
        [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
    )
}

fn validate_mesh(mesh: &Mesh) {
    assert!(!mesh.positions.is_empty(), "positions must not be empty");
    assert!(!mesh.normals.is_empty(), "normals must not be empty");
    assert!(!mesh.uvs.is_empty(), "uvs must not be empty");
    assert!(!mesh.indices.is_empty(), "indices must not be empty");
    assert_eq!(
        mesh.positions.len(),
        mesh.normals.len(),
        "positions and normals must have same length"
    );
    assert_eq!(
        mesh.positions.len(),
        mesh.uvs.len(),
        "positions and uvs must have same length"
    );
    let max_index = mesh.positions.len() as u32;
    for &idx in &mesh.indices {
        assert!(idx < max_index, "index {idx} out of bounds (vertex count {max_index})");
    }
    assert_eq!(
        mesh.vertex_format,
        MeshVertexAttributes::PositionNormalUv,
        "vertex format must be PositionNormalUv"
    );
}

#[test]
fn cube_mesh_valid() {
    let mesh = cube_mesh();
    validate_mesh(&mesh);
    assert_eq!(mesh.positions.len(), 24);
    assert_eq!(mesh.indices.len(), 36);
    assert_eq!(mesh.bounds.min, glam::Vec3::new(-0.5, -0.5, -0.5));
    assert_eq!(mesh.bounds.max, glam::Vec3::new(0.5, 0.5, 0.5));
}

#[test]
fn sphere_mesh_valid() {
    let mesh = sphere_mesh(32, 16);
    validate_mesh(&mesh);
    assert_eq!(mesh.bounds.min, glam::Vec3::new(-0.5, -0.5, -0.5));
    assert_eq!(mesh.bounds.max, glam::Vec3::new(0.5, 0.5, 0.5));
    assert_eq!(mesh.positions.len(), (16 + 1) * (32 + 1));
}

#[test]
fn plane_mesh_valid() {
    let mesh = plane_mesh();
    validate_mesh(&mesh);
    assert_eq!(mesh.positions.len(), 4);
    assert_eq!(mesh.indices.len(), 6);
    assert_eq!(mesh.bounds.min, glam::Vec3::new(-0.5, 0.0, -0.5));
    assert_eq!(mesh.bounds.max, glam::Vec3::new(0.5, 0.0, 0.5));
}

#[test]
fn capsule_mesh_valid() {
    let mesh = capsule_mesh(32, 8);
    validate_mesh(&mesh);
    assert_eq!(mesh.bounds.min, glam::Vec3::new(-0.25, -0.75, -0.25));
    assert_eq!(mesh.bounds.max, glam::Vec3::new(0.25, 0.75, 0.25));
}

#[test]
fn primitive_winding_is_outward() {
    let cube = cube_mesh();
    let sphere = sphere_mesh(32, 16);
    let capsule = capsule_mesh(32, 8);

    let cube_volume = signed_volume(&cube);
    let sphere_volume = signed_volume(&sphere);
    let capsule_volume = signed_volume(&capsule);

    assert!(cube_volume > 0.0, "cube signed volume was {cube_volume}");
    assert!(sphere_volume > 0.0, "sphere signed volume was {sphere_volume}");
    assert!(capsule_volume > 0.0, "capsule signed volume was {capsule_volume}");

    let plane = plane_mesh();
    let plane_triangles = plane.indices.as_chunks::<3>().0;
    assert_eq!(plane_triangles.len(), 2);
    for triangle in plane_triangles {
        assert_eq!(triangle_normal(&plane, triangle), [0.0, 1.0, 0.0]);
    }
}

#[test]
fn curved_primitives_preallocate_exact_geometry_buffers() {
    let sphere = sphere_mesh(32, 16);
    let sphere_vertices = sphere_vertex_count(32, 16);
    let sphere_indices = sphere_index_count(32, 16);
    assert_eq!(sphere.positions.len(), sphere_vertices);
    assert_eq!(sphere.normals.len(), sphere_vertices);
    assert_eq!(sphere.uvs.len(), sphere_vertices);
    assert_eq!(sphere.positions.capacity(), sphere_vertices);
    assert_eq!(sphere.normals.capacity(), sphere_vertices);
    assert_eq!(sphere.uvs.capacity(), sphere_vertices);
    assert_eq!(sphere.indices.len(), sphere_indices);
    assert_eq!(sphere.indices.capacity(), sphere_indices);

    let capsule = capsule_mesh(32, 8);
    let capsule_vertices = capsule_vertex_count(32, 8);
    let capsule_indices = capsule_index_count(32, 8);
    assert_eq!(capsule.positions.len(), capsule_vertices);
    assert_eq!(capsule.normals.len(), capsule_vertices);
    assert_eq!(capsule.uvs.len(), capsule_vertices);
    assert_eq!(capsule.positions.capacity(), capsule_vertices);
    assert_eq!(capsule.normals.capacity(), capsule_vertices);
    assert_eq!(capsule.uvs.capacity(), capsule_vertices);
    assert_eq!(capsule.indices.len(), capsule_indices);
    assert_eq!(capsule.indices.capacity(), capsule_indices);
}

#[test]
fn interleave_position_normal_output() {
    let mesh = plane_mesh();
    let interleaved = interleave_position_normal(&mesh);
    assert_eq!(interleaved.len(), mesh.positions.len() * 6);
    assert_eq!(interleaved[0], -0.5);
    assert_eq!(interleaved[1], 0.0);
    assert_eq!(interleaved[2], 0.5);
    assert_eq!(interleaved[3], 0.0);
    assert_eq!(interleaved[4], 1.0);
    assert_eq!(interleaved[5], 0.0);
}
