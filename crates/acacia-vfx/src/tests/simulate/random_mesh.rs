// -----------------------------------------------------------------------
// Per-step spawn RNG decorrelation (sub-millisecond dt)
// -----------------------------------------------------------------------

/// A sphere-shape effect whose spawn position and speed are RNG-driven, so
/// reused vs. distinct RNG streams are observable in the spawned particles.
fn sphere_effect(spawn_rate: f32) -> ParticleEffect {
    ParticleEffect {
        spawn_rate,
        speed_range: (1.0, 5.0),
        lifetime_range: (1000.0, 1000.0),
        max_particles: 1000,
        shape: EmitterShapeDesc::Sphere { radius: 1.0 },
        ..Default::default()
    }
}

#[test]
fn sub_millisecond_steps_draw_distinct_spawn_randomness() {
    // 100 us per step is sub-millisecond, so whole-millisecond stream
    // quantization mapped both steps onto the same RNG stream and made step
    // 2's spawns a carbon copy of step 1's. With microsecond resolution the
    // two steps draw distinct streams and spawn different particles.
    let dt = 0.0001_f32; // 100 us, < 1 ms
    let effect = sphere_effect(20_000.0); // 20000 * 0.0001 = 2 spawns/step

    let mut emitter = ParticleSystem3D::new(Handle::new(AssetId::new()));
    emitter.seed = 12345;
    emitter.max_particles = 1000;

    // Step 1 spawns 2 particles (indices 0,1).
    step_3d(&mut emitter, &effect, dt, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), 2);
    let s1 = [
        emitter.particles().positions()[0],
        emitter.particles().positions()[1],
    ];

    // Step 2 spawns 2 more (indices 2,3) from a sub-ms-later elapsed.
    step_3d(&mut emitter, &effect, dt, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), 4);
    let s2 = [
        emitter.particles().positions()[2],
        emitter.particles().positions()[3],
    ];

    // The second step's spawns must not be a replay of the first step's
    // (which is exactly what the millisecond-quantized stream produced).
    assert!(
        s2[0] != s1[0] || s2[1] != s1[1],
        "consecutive sub-ms steps reused the same spawn RNG stream: {s1:?} vs {s2:?}"
    );
}

#[test]
fn fixed_seed_and_step_sequence_replays_identically() {
    // Determinism guarantee: the same seed driven through the same step/dt
    // sequence (including sub-ms steps) must reproduce identical particle
    // state bit-for-bit, independent of the stream resolution change.
    let effect = sphere_effect(20_000.0);
    // A mix of sub-ms and normal steps.
    let dts = [0.0001_f32, 0.0001, 0.0002, 0.016, 0.0001, 0.005];

    let run = || {
        let mut e = ParticleSystem3D::new(Handle::new(AssetId::new()));
        e.seed = 99;
        e.max_particles = 1000;
        for &dt in &dts {
            e.simulate_step(&effect, dt, Vec3::ZERO, |v| v);
        }
        (
            e.particles().positions().to_vec(),
            e.particles().velocities().to_vec(),
            e.particles().lifetimes().to_vec(),
        )
    };

    let (pos_a, vel_a, life_a) = run();
    let (pos_b, vel_b, life_b) = run();
    assert_eq!(pos_a, pos_b, "positions diverged across identical replays");
    assert_eq!(vel_a, vel_b, "velocities diverged across identical replays");
    assert_eq!(
        life_a, life_b,
        "lifetimes diverged across identical replays"
    );
    assert!(!pos_a.is_empty(), "expected the run to actually spawn");
}

// -----------------------------------------------------------------------
// MeshSurface CPU spawn (resolve + cache + spawn ON the surface)
// -----------------------------------------------------------------------
//
// The CPU analogue of the GPU `gpu_spawn_mesh_surface_quad_on_gpu` /
// `..._no_data_falls_back_to_point_on_gpu` tests: a `MeshSurface` emitter must
// spawn ON the mesh surface once its mesh resolves through the AssetServer (the
// same resolve + per-mesh cache the GPU prepare path uses), and take the Point
// fallback (origin) while the mesh is unresolved. Asserts the SAME bounds the
// shape-level `mesh_surface_samples_on_quad` test asserts, but driven through
// the cache + `simulate_step_with(..., mesh_data)` seam the ECS system uses.

// `AssetServer` / `HandleState` come from the module-level imports via
// `use super::*`; only the mesh-asset helpers are new here.
use acacia_mesh::{encode_mesh, BoundingBox, Mesh, MeshLoader, VertexFormat};

/// The unit quad in the XZ plane (two triangles, +Y normals) — identical to
/// the `shape.rs::quad_mesh` and the GPU test's `unit_quad_mesh`.
fn quad_mesh() -> Mesh {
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

/// An AssetServer with `MeshLoader` registered and `mesh` synchronously loaded
/// under `id`, so `resolve_mesh_sample_data` finds it `Loaded` (mirrors the
/// `load_from_bytes` setup in acacia-mesh / acacia-animation3d tests).
fn server_with_loaded_mesh(id: AssetId, mesh: &Mesh) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    let bytes = encode_mesh(mesh);
    let handle = server.load_from_bytes::<Mesh>(id, &bytes);
    assert_eq!(
        handle.state(),
        HandleState::Loaded,
        "test mesh must load synchronously"
    );
    server
}

/// A MeshSurface effect: zero speed keeps spawned particles AT their sampled
/// surface position (no drift), so the position bounds are exactly the
/// triangle bounds. Long lifetime so nothing dies before the assertions.
fn mesh_surface_effect(mesh_id: AssetId) -> ParticleEffect {
    ParticleEffect {
        spawn_rate: 1000.0,
        speed_range: (0.0, 0.0),
        lifetime_range: (1000.0, 1000.0),
        max_particles: 1000,
        shape: EmitterShapeDesc::MeshSurface {
            mesh: acacia_core::AssetRef::new(mesh_id),
        },
        ..Default::default()
    }
}

#[test]
fn mesh_surface_emitter_spawns_on_mesh_surface() {
    // Resolve the quad mesh through the AssetServer, cache its sampling data,
    // and run a MeshSurface emitter: every spawned particle must lie ON the
    // quad (y == 0, x/z in [0, 1]) — NOT at the origin (the inert fallback the
    // old `None` path produced). Same bounds the GPU quad test asserts.
    let mesh_id = AssetId::new();
    let mesh = quad_mesh();
    let server = server_with_loaded_mesh(mesh_id, &mesh);

    let mut cache = crate::shape::MeshSampleDataCache::new();
    let effect = mesh_surface_effect(mesh_id);

    let mut emitter = ParticleSystem3D::new(Handle::new(mesh_id));
    emitter.seed = 7;
    emitter.max_particles = 1000;

    // Drive several steps so a few hundred particles spawn from the surface.
    let mut total_off_origin = 0u32;
    for _ in 0..10 {
        let EmitterShapeDesc::MeshSurface { mesh } = &effect.shape else {
            unreachable!("effect is MeshSurface");
        };
        let mesh_data = cache.get_or_build(&server, mesh.id());
        assert!(
            mesh_data.is_some(),
            "loaded mesh must resolve to sampling data"
        );
        emitter.simulate_step_with(
            &effect,
            0.01,
            Vec3::ZERO,
            |v| v,
            None,
            true,
            None,
            mesh_data,
        );
    }

    let count = emitter.particle_count() as usize;
    assert!(count > 0, "MeshSurface emitter must spawn particles");
    let positions = emitter.particles().positions();
    let velocities = emitter.particles().velocities();
    for i in 0..count {
        let pos = positions[i];
        // On the quad surface: in-plane (y == 0) and within the quad bounds.
        assert!(pos.y.abs() < 1e-4, "particle off the quad plane: {pos:?}");
        assert!(
            (-1e-4..=1.0 + 1e-4).contains(&pos.x),
            "particle x out of quad bounds: {pos:?}"
        );
        assert!(
            (-1e-4..=1.0 + 1e-4).contains(&pos.z),
            "particle z out of quad bounds: {pos:?}"
        );
        // Spawn direction is the quad's +Y face normal; speed is 0 so the
        // stored velocity is exactly zero (dir * 0). The KEY parity assertion
        // is the position landing on the surface rather than at the origin.
        assert!(velocities[i].abs_diff_eq(Vec3::ZERO, 1e-5));
        if pos != Vec3::ZERO {
            total_off_origin += 1;
        }
    }
    // The whole point of the fix: particles are spread over the surface, not
    // pinned to the origin (which is what the old None/Point fallback gave for
    // a loaded MeshSurface emitter). The quad does not pass through the origin
    // except at one corner vertex, so the vast majority are strictly off it.
    assert!(
        total_off_origin as f32 > 0.9 * count as f32,
        "expected particles spread across the surface, not at the origin \
             ({total_off_origin}/{count} off-origin)"
    );

    // The mesh sampling data was built once and cached (reused every frame),
    // mirroring the GPU per-mesh buffer cache (`mesh_cache_len == 1`).
    assert_eq!(cache.len(), 1, "mesh sampling data must be cached once");
    assert!(cache.contains(mesh_id));
}

#[test]
fn mesh_surface_emitter_without_loaded_mesh_falls_back_to_point() {
    // CPU/GPU parity for the no-data path: with the mesh unresolved (not in the
    // AssetServer and no catalog entry), the cache yields None and the emitter
    // spawns at the origin (Point fallback) — the GPU's `mesh_triangle_count
    // == 0` behavior. Nothing is cached, so once the mesh loads the emitter
    // begins sampling the surface.
    let mesh_id = AssetId::new();
    let server = AssetServer::new(); // mesh never loaded / unknown
    let mut cache = crate::shape::MeshSampleDataCache::new();
    let effect = mesh_surface_effect(mesh_id);

    let mut emitter = ParticleSystem3D::new(Handle::new(mesh_id));
    emitter.max_particles = 1000;

    let EmitterShapeDesc::MeshSurface { mesh } = &effect.shape else {
        unreachable!("effect is MeshSurface");
    };
    let mesh_data = cache.get_or_build(&server, mesh.id());
    assert!(
        mesh_data.is_none(),
        "an unresolved mesh must not yield sampling data"
    );
    emitter.simulate_step_with(
        &effect,
        0.01,
        Vec3::ZERO,
        |v| v,
        None,
        true,
        None,
        mesh_data,
    );

    let count = emitter.particle_count() as usize;
    assert!(count > 0, "Point fallback still spawns particles");
    let positions = emitter.particles().positions();
    for position in positions.iter().take(count) {
        assert_eq!(
            *position,
            Vec3::ZERO,
            "no-data MeshSurface must spawn at the origin (Point fallback)"
        );
    }
    // Nothing is cached for an unresolved mesh, so a later frame retries the
    // resolve once the mesh finishes loading.
    assert!(
        cache.is_empty(),
        "an unresolved mesh must not be cached (retried until Loaded)"
    );
}
