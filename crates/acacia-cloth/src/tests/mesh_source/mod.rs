use super::*;
use acacia_app::App;
use acacia_ecs::FixedTimestep;
use acacia_mesh::{BoundingBox, MeshLoader, VertexFormat, encode_mesh};
use glam::Vec3;

use crate::cloth_data::ClothSkinningCoefficient;
use crate::plugin::ClothPlugin;

/// A unit quad in the XY plane: four vertices, five unique edges, one
/// interior edge shared by the two triangles.
fn quad_mesh() -> Mesh {
    Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
        ],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2, 1, 3, 2],
        bounds: BoundingBox {
            min: [0.0, -1.0, 0.0],
            max: [1.0, 0.0, 0.0],
        },
        vertex_format: VertexFormat::PositionNormal,
        lods: Vec::new(),
    }
}

fn load_mesh(app: &mut App, id: AssetId, mesh: &Mesh) {
    let bytes = encode_mesh(mesh).unwrap();
    let server = app.world.resource_mut::<AssetServer>();
    server.register_loader(MeshLoader);
    let handle = server.load_from_bytes::<Mesh>(id, &bytes);
    assert_eq!(
        handle.state(),
        HandleState::Loaded,
        "the test mesh must load synchronously"
    );
}

fn cloth_app() -> App {
    let mut app = App::new();
    app.add_plugin(ClothPlugin);
    if app.world.get_resource::<AssetServer>().is_none() {
        app.add_resource(AssetServer::new());
    }
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 1.0 / 60.0,
        delta_secs: 1.0 / 60.0,
        ..FixedTimestep::new()
    });
    app
}

#[test]
fn an_authored_mesh_becomes_particles_and_constraints() {
    let mut app = cloth_app();
    let mesh_id = AssetId::new();
    load_mesh(&mut app, mesh_id, &quad_mesh());

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            mesh: mesh_id,
            use_gravity: false,
            ..Default::default()
        },
    );

    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert_eq!(cloth.particles.len(), 4);
    assert_eq!(cloth.stretch_constraints.len(), 5);
    assert_eq!(cloth.bend_constraints.len(), 1);
    assert_eq!(cloth.generated_mesh, mesh_id);
}

#[test]
fn the_solver_moves_generated_particles_under_gravity() {
    let mut app = cloth_app();
    let mesh_id = AssetId::new();
    load_mesh(&mut app, mesh_id, &quad_mesh());

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            mesh: mesh_id,
            solver_frequency: 1,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            ..Default::default()
        },
    );

    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert_eq!(cloth.particles.len(), 4);
    // Rest positions sit at y = 0 and y = -1; one solved tick must have
    // moved every one of them down, which only happens if generation ran
    // ahead of the fixed-update solver in the same frame.
    assert!(cloth.particles[0].position.y < 0.0);
    assert!(cloth.particles[2].position.y < -1.0);
    assert!(
        cloth
            .particles
            .iter()
            .all(|particle| particle.velocity.y < 0.0)
    );
}

#[test]
fn authored_pins_hold_a_generated_cloth_up() {
    let mut app = cloth_app();
    let mesh_id = AssetId::new();
    load_mesh(&mut app, mesh_id, &quad_mesh());

    // Same mesh, same gravity; only the authored coefficients differ.
    let hung = app.world.spawn();
    app.world.insert(
        hung,
        ClothData {
            mesh: mesh_id,
            solver_frequency: 4,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            coefficients: vec![
                ClothSkinningCoefficient::default(),
                ClothSkinningCoefficient::default(),
            ],
            ..Default::default()
        },
    );
    let loose = app.world.spawn();
    app.world.insert(
        loose,
        ClothData {
            mesh: mesh_id,
            solver_frequency: 4,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            ..Default::default()
        },
    );

    for _ in 0..60 {
        app.update();
    }

    let hung = app.world.get::<ClothData>(hung).unwrap();
    assert_eq!(hung.particles[0].position, Vec3::new(0.0, 0.0, 0.0));
    assert_eq!(hung.particles[1].position, Vec3::new(1.0, 0.0, 0.0));
    assert!(
        hung.particles[2].position.y > -1.5,
        "the unpinned edge must hang from the pins, y = {}",
        hung.particles[2].position.y
    );

    let loose = app.world.get::<ClothData>(loose).unwrap();
    assert!(
        loose.particles[0].position.y < -3.0,
        "an unpinned cloth falls off the world, y = {}",
        loose.particles[0].position.y
    );
}

#[test]
fn a_cloth_stays_empty_until_its_mesh_arrives() {
    let mut app = cloth_app();
    let mesh_id = AssetId::new();

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            mesh: mesh_id,
            use_gravity: true,
            ..Default::default()
        },
    );

    // The mesh is unknown to the server: several frames of solving an empty
    // cloth must be inert rather than a panic or a half-built state.
    for _ in 0..3 {
        app.update();
    }
    {
        let cloth = app.world.get::<ClothData>(entity).unwrap();
        assert!(cloth.particles.is_empty());
        assert!(cloth.stretch_constraints.is_empty());
        assert_eq!(cloth.generated_mesh, AssetId::NIL);
    }
    assert!(app.world.resource::<ClothGeometryCache>().is_empty());

    load_mesh(&mut app, mesh_id, &quad_mesh());
    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert_eq!(cloth.particles.len(), 4);
    assert_eq!(cloth.stretch_constraints.len(), 5);
    assert_eq!(cloth.generated_mesh, mesh_id);
}

#[test]
fn geometry_is_built_once_per_mesh_and_reused() {
    let mut app = cloth_app();
    let mesh_id = AssetId::new();
    load_mesh(&mut app, mesh_id, &quad_mesh());

    for _ in 0..3 {
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            ClothData {
                mesh: mesh_id,
                use_gravity: false,
                ..Default::default()
            },
        );
    }

    app.update();
    app.update();

    let cache = app.world.resource::<ClothGeometryCache>();
    assert_eq!(cache.len(), 1, "one mesh must build one cache entry");
    assert!(cache.contains(mesh_id));
}

#[test]
fn clearing_the_mesh_reference_drops_the_derived_geometry() {
    let mut app = cloth_app();
    let mesh_id = AssetId::new();
    load_mesh(&mut app, mesh_id, &quad_mesh());

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            mesh: mesh_id,
            use_gravity: false,
            ..Default::default()
        },
    );
    app.update();
    assert_eq!(
        app.world.get::<ClothData>(entity).unwrap().particles.len(),
        4
    );

    app.world.get_mut::<ClothData>(entity).unwrap().mesh = AssetId::NIL;
    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert!(cloth.particles.is_empty());
    assert!(cloth.bend_constraints.is_empty());
    assert_eq!(cloth.generated_mesh, AssetId::NIL);
}

#[test]
fn a_cloth_without_a_mesh_keeps_its_authored_particles() {
    let mut app = cloth_app();

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            use_gravity: false,
            particles: vec![crate::cloth_data::ClothParticle::new(
                Vec3::new(3.0, 4.0, 5.0),
                1.0,
            )],
            ..Default::default()
        },
    );

    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert_eq!(cloth.particles.len(), 1);
    assert_eq!(cloth.particles[0].position, Vec3::new(3.0, 4.0, 5.0));
}
