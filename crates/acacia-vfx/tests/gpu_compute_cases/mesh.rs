/// A single XZ-plane triangle with authored +Y normals.
fn single_triangle_mesh() -> acacia_mesh::Mesh {
    acacia_mesh::Mesh {
        positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
        normals: vec![[0.0, 1.0, 0.0]; 3],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: acacia_mesh::BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 0.0, 2.0],
        },
        vertex_format: acacia_mesh::VertexFormat::PositionNormal,
        lods: Vec::new(),
    }
}

/// A unit quad in the XZ plane (two triangles), normal +Y. verts
/// (0,0,0)-(1,0,0)-(1,0,1)-(0,0,1), indices [0,1,2, 0,2,3]. Identical to the CPU
/// `shape.rs::quad_mesh` used by `mesh_surface_samples_on_quad`.
fn unit_quad_mesh() -> acacia_mesh::Mesh {
    acacia_mesh::Mesh {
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
        bounds: acacia_mesh::BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.0, 1.0],
        },
        vertex_format: acacia_mesh::VertexFormat::PositionNormal,
        lods: Vec::new(),
    }
}

#[test]
fn gpu_spawn_mesh_surface_single_triangle_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);
    let mut state = acacia_vfx::GpuParticleState::default();

    let mesh = single_triangle_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("one positive-area triangle");
    let mesh_id = acacia_core::AssetId::new();

    let speed = 3.0_f32;
    let spawn_n = 2048u32;
    let out =
        spawn_mesh_surface_readback(gpu, &pipelines, &mut state, mesh_id, &data, speed, spawn_n);
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");
    // The mesh buffer was uploaded + cached once.
    assert_eq!(state.mesh_cache_len(), 1);
    assert!(state.has_mesh(mesh_id));

    // Every spawned position lies ON the triangle: in-plane (y == 0) and inside
    // the triangle's barycentric region (x >= 0, z >= 0, x + z <= 2). The
    // direction is exactly the face normal +Y.
    let mut max_x = 0.0_f32;
    let mut max_z = 0.0_f32;
    for (pos, vel) in &out {
        prop_close(pos[1], 0.0, 1e-3, "mesh-surface position in-plane (y == 0)");
        prop_ge(
            pos[0],
            -1e-3,
            "mesh-surface position x >= 0 (triangle bound)",
        );
        prop_ge(
            pos[2],
            -1e-3,
            "mesh-surface position z >= 0 (triangle bound)",
        );
        prop_le(
            pos[0] + pos[2],
            2.0 + 1e-3,
            "mesh-surface position within the triangle (x + z <= 2)",
        );
        max_x = max_x.max(pos[0]);
        max_z = max_z.max(pos[2]);

        // Direction == +Y face normal; |velocity| == speed.
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "mesh-surface |velocity| == speed");
        let dir = [vel[0] / s, vel[1] / s, vel[2] / s];
        prop_close(
            dir[0],
            0.0,
            1e-3,
            "mesh-surface dir.x == 0 (face normal +Y)",
        );
        prop_close(
            dir[1],
            1.0,
            1e-3,
            "mesh-surface dir.y == 1 (face normal +Y)",
        );
        prop_close(
            dir[2],
            0.0,
            1e-3,
            "mesh-surface dir.z == 0 (face normal +Y)",
        );
    }
    // The sampling should actually populate the triangle interior, not cluster at
    // one vertex.
    assert!(
        max_x > 0.8,
        "mesh spawn should spread across x; max_x = {max_x}"
    );
    assert!(
        max_z > 0.8,
        "mesh spawn should spread across z; max_z = {max_z}"
    );

    eprintln!(
        "gpu_spawn_mesh_surface_single_triangle_on_gpu: ran on {:?}; {} particles \
         on the triangle, dir == +Y, max (x,z) = ({max_x:.3}, {max_z:.3})",
        gpu.adapter_info().backend,
        out.len(),
    );
}

#[test]
fn gpu_spawn_mesh_surface_quad_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);
    let mut state = acacia_vfx::GpuParticleState::default();

    let mesh = unit_quad_mesh();
    let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
    assert_eq!(data.triangle_count(), 2);
    let mesh_id = acacia_core::AssetId::new();

    let speed = 2.0_f32;
    let spawn_n = 4000u32;
    let out =
        spawn_mesh_surface_readback(gpu, &pipelines, &mut state, mesh_id, &data, speed, spawn_n);
    assert_eq!(out.len(), spawn_n as usize, "every spawn slot must be live");

    // Same bound as the CPU `mesh_surface_samples_on_quad`: every position is on
    // the quad (y == 0, x and z within [0, 1]) and the direction is +Y.
    let mut count_tri_a = 0usize; // x + z <= 1 (the [0,1,2] triangle)
    let mut count_tri_b = 0usize; // x + z >= 1 (the [0,2,3] triangle)
    let mut sum_xz = [0.0_f64; 2];
    for (pos, vel) in &out {
        prop_close(pos[1], 0.0, 1e-3, "quad position in-plane (y == 0)");
        prop_ge(pos[0], -1e-3, "quad position x >= 0");
        prop_le(pos[0], 1.0 + 1e-3, "quad position x <= 1");
        prop_ge(pos[2], -1e-3, "quad position z >= 0");
        prop_le(pos[2], 1.0 + 1e-3, "quad position z <= 1");
        let s = len3(*vel);
        prop_close(s, speed, 1e-3, "quad |velocity| == speed");
        let dir = [vel[0] / s, vel[1] / s, vel[2] / s];
        prop_close(dir[1], 1.0, 1e-3, "quad direction is +Y face normal");

        if pos[0] + pos[2] <= 1.0 {
            count_tri_a += 1;
        } else {
            count_tri_b += 1;
        }
        sum_xz[0] += pos[0] as f64;
        sum_xz[1] += pos[2] as f64;
    }

    // Both equal-area triangles must be populated (area-weighted selection picks
    // each ~50% of the time). A loose split bound (each in 35%..65%) confirms the
    // cumulative-area binary search spreads spawns across both triangles rather
    // than collapsing onto one.
    let total = out.len() as f64;
    let frac_a = count_tri_a as f64 / total;
    assert!(
        (0.35..=0.65).contains(&frac_a),
        "area-weighted selection must hit both quad triangles ~evenly; \
         tri A fraction = {frac_a:.3} (A={count_tri_a}, B={count_tri_b})"
    );
    // Mean position should sit near the quad center (0.5, 0.5) for a uniform fill.
    let mean = [sum_xz[0] / total, sum_xz[1] / total];
    assert!(
        (mean[0] - 0.5).abs() < 0.08 && (mean[1] - 0.5).abs() < 0.08,
        "uniform surface fill should center near (0.5, 0.5); got {mean:?}"
    );

    let n = out.len();
    let (mx, mz) = (mean[0], mean[1]);
    eprintln!(
        "gpu_spawn_mesh_surface_quad_on_gpu: ran on {:?}; {n} particles on the quad, \
         tri split A/B = {count_tri_a}/{count_tri_b}, mean (x,z) = ({mx:.3}, {mz:.3})",
        gpu.adapter_info().backend,
    );
}

#[test]
fn gpu_spawn_mesh_surface_no_data_falls_back_to_point_on_gpu() {
    // A MeshSurface emitter with mesh_triangle_count == 0 (mesh not resolved yet)
    // must fall back to the Point behavior: spawn at the origin with a random
    // unit-direction — exactly the CPU `MeshSurface`-without-data path.
    let Some(gpu) = try_init_gpu() else { return };
    let pipelines = VfxGpuPipelines::new(gpu);

    let speed = 2.0_f32;
    let spawn_n = 512u32;
    // shape_kind = MeshSurface but no triangles bound -> Point fallback. Reuse the
    // analytic helper (it binds the dummy mesh + sets mesh_triangle_count = 0).
    let out = spawn_shape_readback(
        gpu,
        &pipelines,
        ShapeKind::MeshSurface,
        [0.0; 4],
        speed,
        spawn_n,
    );
    assert_eq!(out.len(), spawn_n as usize);
    for (pos, vel) in &out {
        prop_close(
            len3(*pos),
            0.0,
            1e-3,
            "no-data mesh-surface spawns at origin",
        );
        prop_close(
            len3(*vel),
            speed,
            1e-3,
            "no-data mesh-surface |velocity| == speed",
        );
    }

    eprintln!(
        "gpu_spawn_mesh_surface_no_data_falls_back_to_point_on_gpu: ran on {:?}; \
         {} particles at the origin (Point fallback)",
        gpu.adapter_info().backend,
        out.len(),
    );
}

// ---------------------------------------------------------------------------
// 8. Spawn-time start color / size / rotation authoring
// ---------------------------------------------------------------------------
//
// The GPU spawn kernel (`particle_spawn.wgsl`) used to hardcode every spawned
// particle to `color = vec4(1,1,1,1)`, `size = 1.0`, `rotation = 0.0`, so GPU
// particles always rendered solid white. It now AUTHORS those from
// `SimParams.start_color / start_size / start_rotation` (which `from_effect`
// defaults to the CPU spawn defaults — opaque white / 1.0 / 0.0). This test
// drives the kernel with a NON-white start color, a NON-unit start size, and a
// non-zero start rotation set directly on `SimParams`, then reads the spawned
// particles back and asserts each carries those exact values. `dt == 0` and the
// BASE sim variant (no over-lifetime modifiers) mean the sim pass leaves the
// spawned color/size/rotation untouched, so the readback is the spawn value.
