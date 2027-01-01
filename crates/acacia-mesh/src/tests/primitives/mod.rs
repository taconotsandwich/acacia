use super::*;
use acacia_core::Vector3;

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
        MeshVertexAttributes::PositionNormalUV,
        "vertex format must be PositionNormalUV"
    );
}

#[test]
fn cube_mesh_valid() {
    let mesh = cube_mesh();
    validate_mesh(&mesh);
    assert_eq!(mesh.positions.len(), 24);
    assert_eq!(mesh.indices.len(), 36);
    assert_eq!(mesh.bounds.min(), Vector3::new(-0.5, -0.5, -0.5));
    assert_eq!(mesh.bounds.max(), Vector3::new(0.5, 0.5, 0.5));
}

#[test]
fn sphere_mesh_valid() {
    let mesh = sphere_mesh(32, 16);
    validate_mesh(&mesh);
    assert_eq!(mesh.bounds.min(), Vector3::new(-0.5, -0.5, -0.5));
    assert_eq!(mesh.bounds.max(), Vector3::new(0.5, 0.5, 0.5));
    assert_eq!(mesh.positions.len(), (16 + 1) * (32 + 1));
}

#[test]
fn plane_mesh_valid() {
    let mesh = plane_mesh();
    validate_mesh(&mesh);
    assert_eq!(mesh.positions.len(), 4);
    assert_eq!(mesh.indices.len(), 6);
    assert_eq!(mesh.bounds.min(), Vector3::new(-0.5, 0.0, -0.5));
    assert_eq!(mesh.bounds.max(), Vector3::new(0.5, 0.0, 0.5));
}

#[test]
fn capsule_mesh_valid() {
    let mesh = capsule_mesh(32, 8);
    validate_mesh(&mesh);
    assert_eq!(mesh.bounds.min(), Vector3::new(-0.25, -0.75, -0.25));
    assert_eq!(mesh.bounds.max(), Vector3::new(0.25, 0.75, 0.25));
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

#[test]
fn every_cube_triangle_covers_half_of_its_face_with_outward_winding() {
    let mesh = cube_mesh();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let normal = triangle_normal(&mesh, triangle);
        let expected = mesh.normals[triangle[0] as usize];
        assert_eq!(normal, expected, "triangle {triangle:?}");
        for &index in triangle {
            assert_eq!(mesh.normals[index as usize], expected);
        }
    }
}

fn assert_position(actual: [f32; 3], expected: [f32; 3]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-6, "{actual} differs from {expected}");
    }
}

#[test]
fn sphere_equator_visits_each_cardinal_direction() {
    let mesh = sphere_mesh(8, 4);
    for (sector, expected) in [
        (0, [0.5, 0.0, 0.0]),
        (2, [0.0, 0.0, 0.5]),
        (4, [-0.5, 0.0, 0.0]),
        (6, [0.0, 0.0, -0.5]),
        (8, [0.5, 0.0, 0.0]),
    ] {
        let index = 18 + sector;
        assert_position(mesh.positions[index], expected);
        assert_position(mesh.normals[index], expected.map(|value| value * 2.0));
        assert_eq!(mesh.uvs[index], [sector as f32 / 8.0, 0.5]);
    }
}

#[test]
fn capsule_rings_follow_the_hemispheres_and_cylinder() {
    let mesh = capsule_mesh(8, 2);
    let diagonal = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
    for (index, expected, uv) in [
        (0, [0.0, 0.75, 0.0], [0.0, 0.0]),
        (9, [diagonal, 0.5 + diagonal, 0.0], [0.0, 1.0 / 6.0]),
        (18, [0.25, 0.5, 0.0], [0.0, 2.0 / 6.0]),
        (27, [0.25, -0.5, 0.0], [0.0, 0.5]),
        (29, [0.0, -0.5, 0.25], [0.25, 0.5]),
        (36, [0.25, -0.5, 0.0], [0.0, 4.0 / 6.0]),
        (45, [diagonal, -0.5 - diagonal, 0.0], [0.0, 5.0 / 6.0]),
        (54, [0.0, -0.75, 0.0], [0.0, 1.0]),
    ] {
        assert_position(mesh.positions[index], expected);
        assert_eq!(mesh.uvs[index], uv);
    }
}

#[test]
fn capsule_quads_connect_adjacent_vertices_across_each_ring_boundary() {
    let mesh = capsule_mesh(8, 2);
    for (offset, expected) in [
        (30, [10, 11, 19, 11, 20, 19]),
        (78, [19, 20, 28, 20, 29, 28]),
        (126, [28, 29, 37, 29, 38, 37]),
        (174, [37, 38, 46, 38, 47, 46]),
    ] {
        assert_eq!(&mesh.indices[offset..offset + 6], &expected);
    }
}
