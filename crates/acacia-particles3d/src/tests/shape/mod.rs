use super::*;
use acacia_core::engine::ToGlam;
use acacia_core::{Aabb3D, Vector3};
use acacia_mesh::MeshVertexAttributes;

fn quad_mesh() -> Mesh {
    // Two triangles forming a unit quad in the XZ plane, normal +Y.
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 1.0)),
        vertex_format: MeshVertexAttributes::PositionNormal,
        lods: Vec::new(),
    })
}

#[test]
fn mesh_sample_data_from_empty_mesh_is_none() {
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: Vec::new(),
        bounds: Aabb3D::ZERO,
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    });
    assert!(MeshSampleData::from_mesh(&mesh).is_none());
}

#[test]
fn mesh_surface_samples_on_quad() {
    let mesh = quad_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    assert_eq!(data.triangle_count(), 2);
    for seed in 0..1000 {
        let draws = [
            seed as f32 / 1000.0,
            ((seed * 37) % 1000) as f32 / 1000.0,
            ((seed * 73) % 1000) as f32 / 1000.0,
        ];
        let (pos, dir) = data.sample(draws);
        // On the quad: y == 0, x and z within [0, 1].
        assert!(pos.y.abs() < 1e-4);
        assert!((0.0..=1.0).contains(&pos.x));
        assert!((0.0..=1.0).contains(&pos.z));
        // Normal is +Y.
        assert!(dir.to_glam().abs_diff_eq(Vec3::Y, 1e-4));
    }
}

#[test]
fn gpu_triangles_pack_matches_cpu_sample_data() {
    // The packed GPU records must carry the SAME positions, normals, and
    // (monotonic) cumulative areas the CPU sampler uses, so the GPU kernel's
    // binary search + barycentric interpolation reproduce the CPU result.
    let mesh = quad_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    let tris = data.gpu_triangles();
    assert_eq!(tris.len(), data.triangle_count());
    assert_eq!(tris.len(), 2);

    // Stride must match the WGSL struct (six vec4 lanes = 96 bytes).
    assert_eq!(MESH_TRIANGLE_GPU_STRIDE, 96);
    assert_eq!(std::mem::size_of::<MeshTriangleGpu>(), 96);

    // Cumulative area is a non-decreasing prefix sum; the last entry equals
    // the reported total area (the value the kernel reads as `total_area`).
    let mut prev = 0.0_f32;
    for t in &tris {
        let cum = t.p0_area[3];
        assert!(cum >= prev, "cumulative area must be non-decreasing");
        prev = cum;
    }
    assert!((tris.last().unwrap().p0_area[3] - data.total_area()).abs() < 1e-6);
    // The unit quad has area 1.0 (two 0.5-area triangles).
    assert!((data.total_area() - 1.0).abs() < 1e-6);

    // Every packed vertex lies on the quad (y == 0, x/z in [0, 1]) and every
    // normal is +Y (the quad's authored normal).
    for t in &tris {
        for p in [t.p0_area, t.p1, t.p2] {
            assert!(p[1].abs() < 1e-6, "vertex y must be 0 on the quad");
            assert!((0.0..=1.0).contains(&p[0]));
            assert!((0.0..=1.0).contains(&p[2]));
        }
        for n in [t.n0, t.n1, t.n2] {
            assert!((n[0]).abs() < 1e-6 && (n[1] - 1.0).abs() < 1e-6 && (n[2]).abs() < 1e-6);
        }
    }
}

#[test]
fn gpu_triangles_without_normals_use_face_normal() {
    // A mesh with no normals: the CPU triplicates the face normal across the
    // three vertices, so the packed normals are all the face normal and the
    // GPU's interpolated normal collapses to it (matching the CPU).
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(2.0, 0.0, 2.0)),
        vertex_format: MeshVertexAttributes::Position,
        lods: Vec::new(),
    });
    let data = MeshSampleData::from_mesh(&mesh).expect("one triangle");
    let tris = data.gpu_triangles();
    assert_eq!(tris.len(), 1);
    // Face normal of a CCW triangle in the XZ plane (edge0 x edge1 = (2,0,0) x
    // (0,0,2) = (0, -4, 0)) normalizes to -Y; all three packed normals match.
    let n0 = [tris[0].n0[0], tris[0].n0[1], tris[0].n0[2]];
    for n in [tris[0].n0, tris[0].n1, tris[0].n2] {
        assert!((n[0] - n0[0]).abs() < 1e-6);
        assert!((n[1] - n0[1]).abs() < 1e-6);
        assert!((n[2] - n0[2]).abs() < 1e-6);
    }
    let nlen = (n0[0] * n0[0] + n0[1] * n0[1] + n0[2] * n0[2]).sqrt();
    assert!((nlen - 1.0).abs() < 1e-5, "face normal must be unit length");
}

#[test]
fn mesh_sample_data_without_indices_uses_sequential() {
    let mut mesh = quad_mesh();
    // Drop indices; positions become two sequential triangles (6 verts).
    *acacia_mesh::engine::positions_mut(&mut mesh) = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ];
    *acacia_mesh::engine::normals_mut(&mut mesh) = vec![[0.0, 1.0, 0.0]; 6];
    *acacia_mesh::engine::indices_mut(&mut mesh) = Vec::new();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    assert_eq!(data.triangle_count(), 2);
}
