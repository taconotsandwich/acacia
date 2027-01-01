//! Live-world writeback test relocated from
//! `acacia_physics2d::systems::writeback`. It syncs a real body into a
//! `RapierBackend2D` (via the multi-world registry) and drives
//! `collect_writeback_data_into`, so it belongs to the backend crate.

use std::sync::Arc;

use acacia_core::Vector2;
use acacia_ecs::{Transform2D, World, WorldTransform2D};

use acacia_physics2d::components::{PrevWorldTransform2D, Rigidbody2D};
use acacia_physics2d::systems::writeback::{PhysicsWritebackScratch2D, collect_writeback_data_into};
use acacia_physics2d::{PhysicsBackend2D, PhysicsWorlds2D, WorldId2D};

use crate::backend::RapierBackend2D;

#[test]
fn writeback_scratch_reuses_snapshot_capacity() {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<PrevWorldTransform2D>("PrevWorldTransform2D");
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        Arc::new(|_gravity: Vector2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
        Vector2::new(0.0, -9.81),
    ));

    let entity = world.spawn();
    let rb = Rigidbody2D::default();
    world.add_component(entity, rb);
    world.add_component(entity, WorldTransform2D::identity());
    world.add_component(entity, Transform2D::identity());

    let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
    worlds
        .get_or_default(WorldId2D(rb.world_id()))
        .sync_entity(entity, &rb, Vector2::ZERO, 0.0, None);
    worlds
        .get_mut(WorldId2D(rb.world_id()))
        .unwrap()
        .set_linear_velocity(entity, Vector2::UNIT_X);

    let mut scratch = PhysicsWritebackScratch2D::default();
    scratch.snapshots.reserve(4);
    let capacity = scratch.snapshots.capacity();

    collect_writeback_data_into(&world, &mut scratch.snapshots);
    assert_eq!(scratch.snapshots.len(), 1);
    assert_eq!(scratch.snapshots.capacity(), capacity);

    collect_writeback_data_into(&world, &mut scratch.snapshots);
    assert_eq!(scratch.snapshots.len(), 1);
    assert_eq!(scratch.snapshots.capacity(), capacity);
}

#[test]
fn writeback_skips_a_disabled_body() {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<PrevWorldTransform2D>("PrevWorldTransform2D");
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        Arc::new(|_gravity: Vector2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
        Vector2::new(0.0, -9.81),
    ));

    let rb = Rigidbody2D::default();
    let spawn = |world: &mut World| {
        let entity = world.spawn();
        world.add_component(entity, rb);
        world.add_component(entity, WorldTransform2D::identity());
        world.add_component(entity, Transform2D::identity());
        world
            .resource_mut::<PhysicsWorlds2D>()
            .get_or_default(WorldId2D(rb.world_id()))
            .sync_entity(entity, &rb, Vector2::ZERO, 0.0, None);
        entity
    };
    let enabled = spawn(&mut world);
    let disabled = spawn(&mut world);
    world.set_component_enabled::<Rigidbody2D>(disabled, false);

    let mut snapshots = Vec::new();
    collect_writeback_data_into(&world, &mut snapshots);
    let written: Vec<_> = snapshots.iter().map(|snapshot| snapshot.0).collect();
    assert_eq!(written, vec![enabled]);
}
