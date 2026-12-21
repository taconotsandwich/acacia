use acacia_core::Aabb3D;
use acacia_mesh::{Mesh, MeshLoader, MeshVertexAttributes, encode_mesh};
use acacia_vfx::unstable::component_kit::MeshSampleDataCache;
use acacia_vfx::{EmitterShapeDesc, MeshRef};

/// The unit quad in the XZ plane (two triangles, +Y normals) — identical to
/// the `shape.rs::quad_mesh` and the GPU test's `unit_quad_mesh`.
fn quad_mesh() -> Mesh {
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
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
        bounds: Aabb3D::new(glam::Vec3::ZERO, glam::Vec3::new(1.0, 0.0, 1.0)),
        vertex_format: MeshVertexAttributes::PositionNormal,
        lods: Vec::new(),
    })
}

/// An AssetServer with `MeshLoader` registered and `mesh` synchronously loaded
/// under `id`, so `resolve_mesh_sample_data` finds it `Loaded` (mirrors the
/// `load_from_bytes` setup in acacia-mesh / acacia-animation3d tests).
fn server_with_loaded_mesh(id: AssetId, mesh: &Mesh) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    let bytes = encode_mesh(mesh).unwrap();
    let handle = server.load_from_bytes::<Mesh>(id, &bytes);
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "test mesh must load synchronously"
    );
    server
}

/// A MeshSurface effect: zero speed keeps spawned particles AT their sampled
/// surface position (no drift), so the position bounds are exactly the
/// triangle bounds. Long lifetime so nothing dies before the assertions.
fn mesh_surface_effect(mesh_id: AssetId) -> ParticleEffect {
    let mut effect = point_effect(1000.0, 1000.0);
    effect.shape = EmitterShapeDesc::MeshSurface {
        mesh: MeshRef::new(mesh_id),
    };
    effect
}

fn mesh_world(mut server: AssetServer, effect: &ParticleEffect, seed: u64) -> (World, Entity) {
    let effect_id = AssetId::new();
    server.register_loader(acacia_vfx::unstable::component_kit::ParticleEffectLoader);
    let value = acacia_binary::to_value(effect).unwrap();
    let handle =
        server.load_from_bytes::<ParticleEffect>(effect_id, &encode_binary_value(&value).unwrap());
    assert_eq!(handle.state(), AssetState::Loaded);
    let mut world = world_3d(effect_id, effect);
    world.insert_resource(server);
    world.insert_resource(time_with_delta(0.01));
    let entity = spawn_emitter_3d(&mut world, effect_id, Vec3::ZERO);
    {
        let emitter = world
            .get_component_mut::<CpuParticleSystem3D>(entity)
            .unwrap();
        emitter.seed = seed;
        emitter.max_particles = 1000;
    }
    (world, entity)
}

#[test]
fn mesh_surface_emitter_spawns_on_mesh_surface() {
    let mesh_id = AssetId::new();
    let server = server_with_loaded_mesh(mesh_id, &quad_mesh());
    let effect = mesh_surface_effect(mesh_id);
    let (mut world, entity) = mesh_world(server, &effect, 7);
    let mut first_surface: Option<*const ()> = None;
    for _ in 0..10 {
        run_simulate_3d(&mut world);
        let mut cache = world.remove_resource::<MeshSampleDataCache>().unwrap();
        let samples = cache
            .get_or_build(
                &world.resource::<AssetServer>(),
                mesh_id,
                &crate::mesh::SOURCE,
            )
            .expect("loaded mesh must resolve to sampling data");
        let pointer = std::ptr::from_ref(samples).cast::<()>();
        if let Some(first) = first_surface {
            assert!(
                std::ptr::eq(pointer, first),
                "mesh sampling data must be cached once"
            );
        } else {
            first_surface = Some(pointer);
        }
        world.insert_resource(cache);
    }
    let emitter = emitter_3d(&world, entity);
    let count = emitter.particle_count() as usize;
    assert!(count > 0, "MeshSurface emitter must spawn particles");
    let mut total_off_origin = 0u32;
    for particle in emitter.live_particles() {
        let pos = particle.position;
        assert!(pos.y.abs() < 1e-4, "particle off the quad plane: {pos:?}");
        assert!(
            (-1e-4..=1.0 + 1e-4).contains(&pos.x),
            "particle x out of quad bounds: {pos:?}"
        );
        assert!(
            (-1e-4..=1.0 + 1e-4).contains(&pos.z),
            "particle z out of quad bounds: {pos:?}"
        );
        assert!(particle.velocity.abs_diff_eq(Vec3::ZERO, 1e-5));
        if pos != Vec3::ZERO {
            total_off_origin += 1;
        }
    }
    assert!(
        total_off_origin as f32 > 0.9 * count as f32,
        "expected particles spread across the surface, not at the origin ({total_off_origin}/{count} off-origin)"
    );
}

#[test]
fn mesh_surface_emitter_without_loaded_mesh_falls_back_to_point() {
    let mesh_id = AssetId::new();
    let effect = mesh_surface_effect(mesh_id);
    let (mut world, entity) = mesh_world(AssetServer::new(), &effect, 0);
    let mut cache = world.remove_resource::<MeshSampleDataCache>().unwrap();
    assert!(
        cache
            .get_or_build(
                &world.resource::<AssetServer>(),
                mesh_id,
                &crate::mesh::SOURCE
            )
            .is_none(),
        "an unresolved mesh must not yield sampling data"
    );
    world.insert_resource(cache);
    run_simulate_3d(&mut world);
    let emitter = emitter_3d(&world, entity);
    assert!(
        emitter.particle_count() > 0,
        "Point fallback still spawns particles"
    );
    for particle in emitter.live_particles() {
        assert_eq!(
            particle.position,
            Vec3::ZERO,
            "no-data MeshSurface must spawn at the origin (Point fallback)"
        );
    }
    drop(emitter);
    {
        let server = world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        let handle = server.load_from_bytes::<Mesh>(mesh_id, &encode_mesh(&quad_mesh()).unwrap());
        assert_eq!(handle.state(), AssetState::Loaded);
    }
    let mut cache = world.remove_resource::<MeshSampleDataCache>().unwrap();
    assert!(
        cache
            .get_or_build(
                &world.resource::<AssetServer>(),
                mesh_id,
                &crate::mesh::SOURCE
            )
            .is_some(),
        "an unresolved mesh must not be cached (retried until Loaded)"
    );
}
