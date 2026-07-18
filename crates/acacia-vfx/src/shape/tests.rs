use super::*;
use acacia_core::AssetId;
use acacia_mesh::{BoundingBox, VertexFormat};
use proptest::prelude::*;
// Disambiguate from `proptest::prelude::Rng` (a re-exported trait).
use super::Rng;

fn quad_mesh() -> Mesh {
    // Two triangles forming a unit quad in the XZ plane, normal +Y.
    Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ],
        normals: vec![[0.0, 1.0, 0.0]; 4],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.0, 1.0],
        },
        vertex_format: VertexFormat::PositionNormal,
        lods: Vec::new(),
    }
}

#[test]
fn point_3d_is_origin_unit_dir() {
    let mut rng = Rng::new(1);
    for _ in 0..100 {
        let (pos, dir) = EmitterShape3D::Point.sample(&mut rng, None);
        assert_eq!(pos, Vec3::ZERO);
        assert!((dir.length() - 1.0).abs() < 1e-5);
    }
}

#[test]
fn mesh_surface_without_data_falls_back_to_point() {
    let handle: Handle<Mesh> = Handle::new(AssetId::new());
    let shape = EmitterShape3D::MeshSurface { mesh: handle };
    let mut rng = Rng::new(2);
    for _ in 0..100 {
        let (pos, dir) = shape.sample(&mut rng, None);
        assert!(pos.is_finite());
        assert_eq!(pos, Vec3::ZERO);
        assert!(dir.is_finite());
        assert!((dir.length() - 1.0).abs() < 1e-5);
    }
}

#[test]
fn mesh_sample_data_from_empty_mesh_is_none() {
    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: Vec::new(),
        bounds: BoundingBox {
            min: [0.0; 3],
            max: [0.0; 3],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };
    assert!(MeshSampleData::from_mesh(&mesh).is_none());
}

#[test]
fn mesh_surface_samples_on_quad() {
    let mesh = quad_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    assert_eq!(data.triangle_count(), 2);
    let handle: Handle<Mesh> = Handle::new(AssetId::new());
    let shape = EmitterShape3D::MeshSurface { mesh: handle };
    let mut rng = Rng::new(3);
    for _ in 0..1000 {
        let (pos, dir) = shape.sample(&mut rng, Some(&data));
        // On the quad: y == 0, x and z within [0, 1].
        assert!(pos.y.abs() < 1e-4);
        assert!((0.0..=1.0).contains(&pos.x));
        assert!((0.0..=1.0).contains(&pos.z));
        // Normal is +Y.
        assert!(dir.abs_diff_eq(Vec3::Y, 1e-4));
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
    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        normals: Vec::new(),
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 0.0, 2.0],
        },
        vertex_format: VertexFormat::Position,
        lods: Vec::new(),
    };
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
    mesh.positions = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0],
    ];
    mesh.normals = vec![[0.0, 1.0, 0.0]; 6];
    mesh.indices = Vec::new();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    assert_eq!(data.triangle_count(), 2);
}

#[test]
fn edge_2d_dir_is_up() {
    let mut rng = Rng::new(4);
    let shape = EmitterShape2D::Edge { length: 4.0 };
    for _ in 0..100 {
        let (pos, dir) = shape.sample(&mut rng);
        assert!(pos.y.abs() < 1e-6);
        assert!((-2.0..=2.0).contains(&pos.x));
        assert_eq!(dir, Vec2::Y);
    }
}

#[test]
fn box_face_normals_are_unit_axis() {
    let mut rng = Rng::new(5);
    let shape = EmitterShape3D::Box {
        half_extents: Vec3::new(1.0, 2.0, 3.0),
    };
    for _ in 0..1000 {
        let (pos, dir) = shape.sample(&mut rng, None);
        assert!(pos.x.abs() <= 1.0 + 1e-5);
        assert!(pos.y.abs() <= 2.0 + 1e-5);
        assert!(pos.z.abs() <= 3.0 + 1e-5);
        assert!((dir.length() - 1.0).abs() < 1e-5);
    }
}

#[test]
fn hemisphere_stays_in_upper_half() {
    let mut rng = Rng::new(6);
    let shape = EmitterShape3D::Hemisphere { radius: 2.0 };
    for _ in 0..1000 {
        let (pos, dir) = shape.sample(&mut rng, None);
        assert!(pos.y >= -1e-5, "pos.y = {}", pos.y);
        assert!(pos.length() <= 2.0 + 1e-4);
        assert!((dir.length() - 1.0).abs() < 1e-5);
    }
}

#[test]
fn rectangle_2d_within_extents() {
    let mut rng = Rng::new(8);
    let shape = EmitterShape2D::Rectangle {
        half_extents: Vec2::new(3.0, 5.0),
    };
    for _ in 0..1000 {
        let (pos, dir) = shape.sample(&mut rng);
        assert!(pos.x.abs() <= 3.0 + 1e-5);
        assert!(pos.y.abs() <= 5.0 + 1e-5);
        assert!((dir.length() - 1.0).abs() < 1e-5);
    }
}

proptest! {
    /// Sphere positions stay within the radius (volume-uniform spawn).
    #[test]
    fn sphere_positions_within_radius(radius in 0.1f32..100.0, seed: u64) {
        let mut rng = Rng::new(seed);
        let shape = EmitterShape3D::Sphere { radius };
        for _ in 0..1000 {
            let (pos, dir) = shape.sample(&mut rng, None);
            prop_assert!(pos.length() <= radius + 1e-4);
            prop_assert!((dir.length() - 1.0).abs() < 1e-4);
        }
    }

    /// Cone directions stay within the half-angle of the +Y axis.
    #[test]
    fn cone_directions_within_angle(
        angle in 0.05f32..(std::f32::consts::FRAC_PI_2),
        radius in 0.1f32..10.0,
        seed: u64,
    ) {
        let mut rng = Rng::new(seed);
        let shape = EmitterShape3D::Cone { angle, radius, length: 1.0 };
        let cos_angle = angle.cos();
        for _ in 0..1000 {
            let (_pos, dir) = shape.sample(&mut rng, None);
            let d = dir.dot(UP_3D);
            prop_assert!(d >= cos_angle - 1e-4, "dot {d} < cos(angle) {cos_angle}");
            prop_assert!((dir.length() - 1.0).abs() < 1e-4);
        }
    }

    /// Circle (2D) positions stay within the radius.
    #[test]
    fn circle_positions_within_radius(radius in 0.1f32..100.0, seed: u64) {
        let mut rng = Rng::new(seed);
        let shape = EmitterShape2D::Circle { radius };
        for _ in 0..1000 {
            let (pos, dir) = shape.sample(&mut rng);
            prop_assert!(pos.length() <= radius + 1e-4);
            prop_assert!((dir.length() - 1.0).abs() < 1e-4);
        }
    }
}
