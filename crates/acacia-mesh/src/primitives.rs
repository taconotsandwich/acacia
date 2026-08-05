use crate::{generate_tangents, BoundingBox, Mesh, VertexFormat};

/// Generate a unit cube mesh (side length 1, centered at origin).
/// 24 vertices (4 per face with unique normals), 36 indices.
pub fn cube_mesh() -> Mesh {
    let s = 0.5f32;
    let positions = vec![
        // Front
        [-s, -s, s],
        [s, -s, s],
        [s, s, s],
        [-s, s, s],
        // Back
        [s, -s, -s],
        [-s, -s, -s],
        [-s, s, -s],
        [s, s, -s],
        // Top
        [-s, s, s],
        [s, s, s],
        [s, s, -s],
        [-s, s, -s],
        // Bottom
        [-s, -s, -s],
        [s, -s, -s],
        [s, -s, s],
        [-s, -s, s],
        // Right
        [s, -s, s],
        [s, -s, -s],
        [s, s, -s],
        [s, s, s],
        // Left
        [-s, -s, -s],
        [-s, -s, s],
        [-s, s, s],
        [-s, s, -s],
    ];
    let normals = vec![
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
    ];
    let uvs = vec![
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 1.0],
        [1.0, 0.0],
        [0.0, 0.0],
    ];
    let mut indices = Vec::with_capacity(36);
    for face in 0..6u32 {
        let base = face * 4;
        indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
    }
    let tangents = generate_tangents(&positions, &normals, &uvs, &indices);
    let uv_sets = vec![uvs.clone()];
    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors: Vec::new(),
        tangents,
        indices,
        bounds: BoundingBox {
            min: [-s, -s, -s],
            max: [s, s, s],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

/// Generate a UV sphere mesh.
///
/// `sectors` controls longitudinal subdivisions, `rings` controls latitudinal
/// subdivisions (stacks). Vertex count is `(rings + 1) * (sectors + 1)`.
/// Default parameters matching the editor: 32 sectors, 16 rings, radius 0.5.
pub fn sphere_mesh(sectors: u32, rings: u32) -> Mesh {
    let radius: f32 = 0.5;
    let vertex_count = sphere_vertex_count(sectors, rings);
    let index_count = sphere_index_count(sectors, rings);

    let mut positions = Vec::with_capacity(vertex_count);
    let mut normals = Vec::with_capacity(vertex_count);
    let mut uvs = Vec::with_capacity(vertex_count);
    let mut indices = Vec::with_capacity(index_count);

    for i in 0..=rings {
        let phi = std::f32::consts::PI * i as f32 / rings as f32;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();

        for j in 0..=sectors {
            let theta = 2.0 * std::f32::consts::PI * j as f32 / sectors as f32;
            let sin_theta = theta.sin();
            let cos_theta = theta.cos();

            let nx = cos_theta * sin_phi;
            let ny = cos_phi;
            let nz = sin_theta * sin_phi;

            positions.push([radius * nx, radius * ny, radius * nz]);
            normals.push([nx, ny, nz]);
            uvs.push([j as f32 / sectors as f32, i as f32 / rings as f32]);
        }
    }

    for i in 0..rings {
        for j in 0..sectors {
            let first = i * (sectors + 1) + j;
            let second = first + sectors + 1;

            if i != 0 {
                indices.push(first);
                indices.push(first + 1);
                indices.push(second);
            }

            if i != rings - 1 {
                indices.push(first + 1);
                indices.push(second + 1);
                indices.push(second);
            }
        }
    }
    let tangents = generate_tangents(&positions, &normals, &uvs, &indices);
    let uv_sets = vec![uvs.clone()];

    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors: Vec::new(),
        tangents,
        indices,
        bounds: BoundingBox {
            min: [-radius, -radius, -radius],
            max: [radius, radius, radius],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

/// Generate a unit plane mesh (1x1, Y-up, centered at origin).
/// 4 vertices, 6 indices (2 triangles).
pub fn plane_mesh() -> Mesh {
    let s = 0.5f32;
    let positions = vec![[-s, 0.0, s], [s, 0.0, s], [s, 0.0, -s], [-s, 0.0, -s]];
    let normals = vec![
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0, 1, 2, 2, 3, 0];
    let tangents = generate_tangents(&positions, &normals, &uvs, &indices);
    let uv_sets = vec![uvs.clone()];
    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors: Vec::new(),
        tangents,
        indices,
        bounds: BoundingBox {
            min: [-s, 0.0, -s],
            max: [s, 0.0, s],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

/// Generate a capsule mesh (two hemispheres connected by a cylinder).
///
/// `sectors` controls circumferential subdivisions, `half_stacks` controls
/// how many rings each hemisphere cap has. Default parameters matching the
/// editor: radius 0.25, half_height 0.5, 32 sectors, 8 half_stacks.
pub fn capsule_mesh(sectors: u32, half_stacks: u32) -> Mesh {
    let radius: f32 = 0.25;
    let half_height: f32 = 0.5;
    let vertex_count = capsule_vertex_count(sectors, half_stacks);
    let index_count = capsule_index_count(sectors, half_stacks);

    let mut positions = Vec::with_capacity(vertex_count);
    let mut normals = Vec::with_capacity(vertex_count);
    let mut uvs = Vec::with_capacity(vertex_count);
    let mut indices = Vec::with_capacity(index_count);

    let ring_width = sectors + 1;

    let total_rings = half_stacks + 1 + half_stacks + 1;

    // Top hemisphere (from pole down to equator)
    for i in 0..=half_stacks {
        let phi = std::f32::consts::FRAC_PI_2 * i as f32 / half_stacks as f32;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();

        let v = i as f32 / total_rings as f32;

        for j in 0..=sectors {
            let theta = 2.0 * std::f32::consts::PI * j as f32 / sectors as f32;
            let sin_theta = theta.sin();
            let cos_theta = theta.cos();

            let nx = cos_theta * sin_phi;
            let ny = cos_phi;
            let nz = sin_theta * sin_phi;

            positions.push([radius * nx, half_height + radius * ny, radius * nz]);
            normals.push([nx, ny, nz]);
            uvs.push([j as f32 / sectors as f32, v]);
        }
    }

    // Cylinder bottom ring
    let cyl_v = (half_stacks + 1) as f32 / total_rings as f32;
    for j in 0..=sectors {
        let theta = 2.0 * std::f32::consts::PI * j as f32 / sectors as f32;
        let sin_theta = theta.sin();
        let cos_theta = theta.cos();

        let nx = cos_theta;
        let nz = sin_theta;

        positions.push([radius * nx, -half_height, radius * nz]);
        normals.push([nx, 0.0, nz]);
        uvs.push([j as f32 / sectors as f32, cyl_v]);
    }

    // Bottom hemisphere (from equator down to pole)
    for i in 0..=half_stacks {
        let phi = std::f32::consts::FRAC_PI_2
            + std::f32::consts::FRAC_PI_2 * i as f32 / half_stacks as f32;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();

        let v = (half_stacks + 1 + 1 + i) as f32 / total_rings as f32;

        for j in 0..=sectors {
            let theta = 2.0 * std::f32::consts::PI * j as f32 / sectors as f32;
            let sin_theta = theta.sin();
            let cos_theta = theta.cos();

            let nx = cos_theta * sin_phi;
            let ny = cos_phi;
            let nz = sin_theta * sin_phi;

            positions.push([radius * nx, -half_height + radius * ny, radius * nz]);
            normals.push([nx, ny, nz]);
            uvs.push([j as f32 / sectors as f32, v]);
        }
    }

    // Top hemisphere indices
    let top_ring_count = half_stacks + 1;
    for i in 0..half_stacks {
        for j in 0..sectors {
            let first = i * ring_width + j;
            let second = first + ring_width;

            if i != 0 {
                indices.push(first);
                indices.push(first + 1);
                indices.push(second);
            }

            indices.push(first + 1);
            indices.push(second + 1);
            indices.push(second);
        }
    }

    // Cylinder indices (top equator -> bottom ring)
    let top_equator_start = half_stacks * ring_width;
    let cyl_bottom_start = top_ring_count * ring_width;
    for j in 0..sectors {
        let a = top_equator_start + j;
        let b = cyl_bottom_start + j;

        indices.push(a);
        indices.push(a + 1);
        indices.push(b);

        indices.push(a + 1);
        indices.push(b + 1);
        indices.push(b);
    }

    // Cylinder bottom -> bottom hemisphere first ring
    let bot_hemi_start = (top_ring_count + 1) * ring_width;
    for j in 0..sectors {
        let a = cyl_bottom_start + j;
        let b = bot_hemi_start + j;

        indices.push(a);
        indices.push(a + 1);
        indices.push(b);

        indices.push(a + 1);
        indices.push(b + 1);
        indices.push(b);
    }

    // Bottom hemisphere indices
    for i in 0..half_stacks {
        for j in 0..sectors {
            let first = bot_hemi_start + i * ring_width + j;
            let second = first + ring_width;

            indices.push(first);
            indices.push(first + 1);
            indices.push(second);

            if i != half_stacks - 1 {
                indices.push(first + 1);
                indices.push(second + 1);
                indices.push(second);
            }
        }
    }

    let max_y = half_height + radius;
    let min_y = -(half_height + radius);
    let tangents = generate_tangents(&positions, &normals, &uvs, &indices);
    let uv_sets = vec![uvs.clone()];

    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors: Vec::new(),
        tangents,
        indices,
        bounds: BoundingBox {
            min: [-radius, min_y, -radius],
            max: [radius, max_y, radius],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn sphere_vertex_count(sectors: u32, rings: u32) -> usize {
    (rings as usize + 1) * (sectors as usize + 1)
}

fn sphere_index_count(sectors: u32, rings: u32) -> usize {
    sectors as usize * rings.saturating_sub(1) as usize * 6
}

fn capsule_vertex_count(sectors: u32, half_stacks: u32) -> usize {
    (2 * half_stacks as usize + 3) * (sectors as usize + 1)
}

fn capsule_index_count(sectors: u32, half_stacks: u32) -> usize {
    let hemisphere_indices_per_sector = match half_stacks {
        0 => 0,
        stacks => 3 + (stacks as usize - 1) * 6,
    };
    sectors as usize * (2 * hemisphere_indices_per_sector + 12)
}

/// Interleave positions and normals into a flat `Vec<f32>` with stride 6
/// (3 position floats + 3 normal floats per vertex). This is the format used
/// by the editor overlay pipelines which use a `PositionNormal` vertex layout.
pub fn interleave_position_normal(mesh: &Mesh) -> Vec<f32> {
    let count = mesh.positions.len();
    let mut out = Vec::with_capacity(count * 6);
    for i in 0..count {
        out.extend_from_slice(&mesh.positions[i]);
        out.extend_from_slice(&mesh.normals[i]);
    }
    out
}

#[cfg(test)]
mod tests {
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
            .chunks_exact(3)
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
            assert!(
                idx < max_index,
                "index {idx} out of bounds (vertex count {max_index})"
            );
        }
        assert_eq!(
            mesh.vertex_format,
            VertexFormat::PositionNormalUv,
            "vertex format must be PositionNormalUv"
        );
    }

    #[test]
    fn cube_mesh_valid() {
        let mesh = cube_mesh();
        validate_mesh(&mesh);
        assert_eq!(mesh.positions.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.bounds.min, [-0.5, -0.5, -0.5]);
        assert_eq!(mesh.bounds.max, [0.5, 0.5, 0.5]);
    }

    #[test]
    fn sphere_mesh_valid() {
        let mesh = sphere_mesh(32, 16);
        validate_mesh(&mesh);
        assert_eq!(mesh.bounds.min, [-0.5, -0.5, -0.5]);
        assert_eq!(mesh.bounds.max, [0.5, 0.5, 0.5]);
        assert_eq!(mesh.positions.len(), (16 + 1) * (32 + 1));
    }

    #[test]
    fn plane_mesh_valid() {
        let mesh = plane_mesh();
        validate_mesh(&mesh);
        assert_eq!(mesh.positions.len(), 4);
        assert_eq!(mesh.indices.len(), 6);
        assert_eq!(mesh.bounds.min, [-0.5, 0.0, -0.5]);
        assert_eq!(mesh.bounds.max, [0.5, 0.0, 0.5]);
    }

    #[test]
    fn capsule_mesh_valid() {
        let mesh = capsule_mesh(32, 8);
        validate_mesh(&mesh);
        assert_eq!(mesh.bounds.min, [-0.25, -0.75, -0.25]);
        assert_eq!(mesh.bounds.max, [0.25, 0.75, 0.25]);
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
        assert!(
            sphere_volume > 0.0,
            "sphere signed volume was {sphere_volume}"
        );
        assert!(
            capsule_volume > 0.0,
            "capsule signed volume was {capsule_volume}"
        );

        let plane = plane_mesh();
        let plane_triangles = plane.indices.chunks_exact(3);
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
}
