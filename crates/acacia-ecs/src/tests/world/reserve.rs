use super::*;
use crate::world_access::WorldAccess;
use acacia_core::engine::EntityBits;

/// Reserve through the atomic cursor, the way a command buffer does, leaving
/// the entity unmaterialized in the entity table.
fn reserve_through_cursor(world: &mut World) -> Entity {
    let cell = WorldAccess::from_world(world);
    cell.reserve_entity()
}

fn release_through_shared_handle(world: &World, entity: Entity) -> bool {
    WorldAccess::from_shared(world).release_reserved_entity(entity)
}

#[test]
fn shared_release_round_trips_the_reserved_id() {
    let mut world = World::new();
    let reserved = reserve_through_cursor(&mut world);

    assert!(release_through_shared_handle(&world, reserved));

    let recycled = world.reserve_entity();
    assert_eq!(recycled.index(), reserved.index());
    assert_eq!(recycled.generation(), reserved.generation() + 1);
    assert!(!world.is_alive(reserved));
    assert!(world.is_alive(recycled));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn shared_release_is_applied_at_the_next_exclusive_allocator_entry() {
    let mut world = World::new();
    let reserved = reserve_through_cursor(&mut world);

    assert!(release_through_shared_handle(&world, reserved));
    assert!(
        world.is_alive(reserved),
        "a shared release is queued, not applied on the spot"
    );
    assert_eq!(world.alive_count(), 1);

    world.materialize_reserved();

    assert!(!world.is_alive(reserved));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn pending_release_applies_before_a_spawn_reuses_the_index() {
    let mut world = World::new();
    let reserved = reserve_through_cursor(&mut world);
    assert!(
        world.entities.is_empty(),
        "a cursor reservation is not materialized until an exclusive call"
    );

    assert!(release_through_shared_handle(&world, reserved));

    let spawned = world.spawn();
    assert_eq!(spawned.index(), reserved.index());
    assert_eq!(spawned.generation(), reserved.generation() + 1);
    assert!(!world.is_alive(reserved));
    assert!(world.is_alive(spawned));
    assert_eq!(world.alive_count(), 1);
    assert_eq!(world.entities.len(), 1);
}

#[test]
fn shared_release_of_a_mutable_reservation_recycles_the_index() {
    let mut world = World::new();
    let reserved = world.reserve_entity();

    assert!(release_through_shared_handle(&world, reserved));

    let recycled = world.reserve_entity();
    assert_eq!(recycled.index(), reserved.index());
    assert_eq!(recycled.generation(), 2);
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn shared_release_of_a_flushed_entity_is_false() {
    let mut world = World::new();
    let entity = world.reserve_entity();
    world.flush_reserved_entity(entity);

    assert!(!release_through_shared_handle(&world, entity));

    world.materialize_reserved();
    assert!(world.is_alive(entity));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn shared_release_of_a_spawned_entity_is_false() {
    let mut world = World::new();
    let entity = world.spawn();

    assert!(!release_through_shared_handle(&world, entity));
    assert!(world.is_alive(entity));
}

#[test]
fn shared_release_of_a_dead_entity_is_false() {
    let mut world = World::new();
    let entity = world.spawn();
    assert!(world.despawn(entity));

    assert!(!release_through_shared_handle(&world, entity));
}

#[test]
fn shared_release_of_a_never_reserved_handle_is_false() {
    let world = World::new();
    assert!(!release_through_shared_handle(&world, Entity::new(3, 1)));
}

#[test]
fn shared_release_of_a_stale_generation_is_false() {
    let mut world = World::new();
    let first = world.reserve_entity();
    assert!(world.release_reserved_entity(first));

    let second = world.reserve_entity();
    assert_eq!(second.index(), first.index());
    assert_ne!(second.generation(), first.generation());

    assert!(!release_through_shared_handle(&world, first));
    assert!(release_through_shared_handle(&world, second));
}

#[test]
fn shared_release_twice_is_false() {
    let mut world = World::new();
    let reserved = reserve_through_cursor(&mut world);

    assert!(release_through_shared_handle(&world, reserved));
    assert!(
        !release_through_shared_handle(&world, reserved),
        "a queued release must not be queued twice"
    );

    world.materialize_reserved();
    assert!(
        !release_through_shared_handle(&world, reserved),
        "an applied release leaves a dead handle"
    );
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn exclusive_release_after_a_shared_release_is_false() {
    let mut world = World::new();
    let reserved = reserve_through_cursor(&mut world);
    assert!(release_through_shared_handle(&world, reserved));

    assert!(
        !world.release_reserved_entity(reserved),
        "the queued release drains first, so the exclusive path finds it dead"
    );
    assert!(!world.is_alive(reserved));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn exclusive_release_still_rolls_back_a_reservation() {
    let mut world = World::new();
    let entity = world.reserve_entity();
    assert_eq!(world.alive_count(), 1);

    assert!(world.release_reserved_entity(entity));
    assert!(!world.is_alive(entity));
    assert_eq!(world.alive_count(), 0);

    let recycled = world.spawn();
    assert_eq!(recycled.index(), entity.index());
    assert_eq!(recycled.generation(), entity.generation() + 1);
}

#[test]
fn shared_release_leaves_a_sibling_reservation_alone() {
    let mut world = World::new();
    let (first, second) = {
        let cell = WorldAccess::from_world(&mut world);
        (cell.reserve_entity(), cell.reserve_entity())
    };

    assert!(release_through_shared_handle(&world, first));
    world.flush_reserved_entity(second);

    assert!(!world.is_alive(first));
    assert!(world.is_alive(second));
    assert_eq!(world.alive_count(), 1);
    assert_eq!(world.entities().collect::<Vec<_>>(), vec![second]);
}

#[test]
fn snapshot_carries_an_unapplied_shared_release() {
    let mut world = World::new();
    let reserved = reserve_through_cursor(&mut world);
    assert!(release_through_shared_handle(&world, reserved));

    let mut snapshot = world.snapshot();
    assert!(snapshot.is_alive(reserved));
    snapshot.materialize_reserved();
    assert!(!snapshot.is_alive(reserved));

    assert!(
        world.is_alive(reserved),
        "draining the snapshot must not touch the source world"
    );
}
