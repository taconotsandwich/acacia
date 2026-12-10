use super::*;
use crate::cloth_data::ClothParticle;
use acacia_ecs::{Phase, Schedule, World};
use glam::Vec3;

#[test]
fn sync_system_adds_mesh_output_component() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![
                ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0),
                ClothParticle::new(Vec3::new(4.0, 5.0, 6.0), 1.0),
            ],
            ..Default::default()
        },
    );

    run_sync_system(&mut world);

    let output = world.get_component::<ClothMeshOutput>(entity).unwrap();
    assert_eq!(output.positions(), &[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]);
    assert!(output.is_dirty());
}

#[test]
fn sync_system_updates_existing_mesh_output() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
            ..Default::default()
        },
    );
    world.add_component(entity, ClothMeshOutput::default());

    world.get_component_mut::<ClothData>(entity).unwrap().particles[0].position = Vec3::new(0.0, -1.0, 0.0);
    run_sync_system(&mut world);

    let output = world.get_component::<ClothMeshOutput>(entity).unwrap();
    assert_eq!(output.positions(), &[[0.0, -1.0, 0.0]]);
    assert!(output.is_dirty());
}

#[test]
fn sync_system_removes_output_when_cloth_is_removed() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::ZERO, 1.0)],
            ..Default::default()
        },
    );
    run_sync_system(&mut world);
    assert!(world.get_component::<ClothMeshOutput>(entity).is_some());

    world.remove_component::<ClothData>(entity);
    run_sync_system(&mut world);

    assert!(world.get_component::<ClothMeshOutput>(entity).is_none());
}

#[test]
fn sync_system_skips_inactive_cloth_until_it_is_enabled() {
    let mut world = World::new();
    world.register_component::<ClothData>("Cloth");
    world.register_component::<ClothMeshOutput>("ClothMeshOutput");
    let entity = world.spawn();
    world.add_component(
        entity,
        ClothData {
            particles: vec![ClothParticle::new(Vec3::new(1.0, 2.0, 3.0), 1.0)],
            ..Default::default()
        },
    );
    world.set_active(entity, false);

    run_sync_system(&mut world);
    assert!(world.get_component::<ClothMeshOutput>(entity).is_none());

    world.set_active(entity, true);
    run_sync_system(&mut world);
    assert!(world.get_component::<ClothMeshOutput>(entity).is_some());
}

fn run_sync_system(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::PreRender, cloth_mesh_output_sync_system);
    schedule.run_once(world);
}
