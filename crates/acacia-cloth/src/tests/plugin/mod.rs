use super::*;
use acacia_app::App;
use acacia_ecs::FixedTimestep;
use glam::Vec3;

use crate::cloth_data::{ClothData, ClothParticle};

#[test]
fn plugin_registers_cloth_component() {
    let mut app = App::new();
    app.add_plugin(ClothPlugin);

    // Verify we can add ClothData to an entity
    let entity = app.world.spawn();
    app.world.insert(entity, ClothData::default());

    let cloth = app.world.get::<ClothData>(entity);
    assert!(cloth.is_some(), "ClothData should be retrievable");
}

#[test]
fn plugin_runs_cloth_solver_in_fixed_update() {
    let mut app = App::new();
    app.add_plugin(ClothPlugin);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 1.0 / 60.0,
        delta_secs: 1.0 / 60.0,
        ..FixedTimestep::new()
    });

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            solver_frequency: 1,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            particles: vec![ClothParticle::new(Vec3::new(0.0, 1.0, 0.0), 1.0)],
            ..Default::default()
        },
    );

    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert!(cloth.particles[0].position.y < 1.0);
}

#[test]
fn plugin_syncs_cloth_mesh_output_in_prerender() {
    let mut app = App::new();
    app.add_plugin(ClothPlugin);

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            use_gravity: false,
            particles: vec![ClothParticle::new(Vec3::new(2.0, 3.0, 4.0), 1.0)],
            ..Default::default()
        },
    );

    app.update();

    let output = app.world.get::<ClothMeshOutput>(entity).unwrap();
    assert_eq!(output.positions(), &[[2.0, 3.0, 4.0]]);
}

#[test]
fn fixed_update_uses_fixed_timestep_delta() {
    let mut app = App::new();
    app.add_plugin(ClothPlugin);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 0.5,
        delta_secs: 0.5,
        ..FixedTimestep::new()
    });

    let entity = app.world.spawn();
    app.world.insert(
        entity,
        ClothData {
            solver_frequency: 1,
            use_gravity: false,
            external_acceleration: Vec3::new(0.0, -4.0, 0.0),
            particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
            ..Default::default()
        },
    );

    app.update();

    let cloth = app.world.get::<ClothData>(entity).unwrap();
    assert!((cloth.particles[0].velocity.y + 2.0).abs() < 1e-5);
    assert!((cloth.particles[0].position.y + 1.0).abs() < 1e-5);
}
