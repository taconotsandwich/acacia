use acacia_core::engine::EntityBits;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use acacia_ecs::{Entity, World};

use crate::StatusCode;
use crate::script_commands::{
    CoreCommand, DeferredWorldScope, WorldCommand, abort_core_commands, clear_commands, exit_deferred,
    flush_core_commands, is_deferred, is_pending_node_root, pending_node_dimension, push_command,
    push_reserved_world_command, take_commands, take_leaked_reserved_roots,
};

fn setup() -> World {
    while is_deferred() {
        exit_deferred();
    }
    assert!(take_commands().is_empty());
    assert!(take_leaked_reserved_roots().is_empty());
    World::new()
}

fn reserve(scope: &mut DeferredWorldScope<'_>) -> Vec<Entity> {
    (0..3).map(|_| scope.world().reserve_entity()).collect()
}

#[test]
fn callback_panic_releases_every_uncommitted_asset_reservation() {
    let mut world = setup();
    let failure = catch_unwind(AssertUnwindSafe(|| {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        push_reserved_world_command(entities, |_| panic!("must not execute discarded spawn"));
        panic!("script callback failed");
    }));
    assert_eq!(
        failure.unwrap_err().downcast_ref::<&str>(),
        Some(&"script callback failed")
    );
    assert_eq!(world.alive_count(), 0);
    assert!(take_commands().is_empty());
    assert!(take_leaked_reserved_roots().is_empty());
    assert!(!is_deferred());
}

#[test]
fn successful_mutation_keeps_materialized_entities_and_releases_unused_reservations() {
    let mut world = setup();
    let entities;
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        entities = reserve(&mut scope);
        let root = entities[0];
        push_reserved_world_command(entities.clone(), move |world| {
            world.flush_reserved_entity(root);
            StatusCode::Ok
        });
        scope.commit();
    }
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(world.is_alive(entities[0]));
    assert!(!world.is_reserved_entity(entities[0]));
    assert!(!world.is_alive(entities[1]));
    assert!(!world.is_alive(entities[2]));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn failed_mutation_reports_status_and_releases_all_unused_reservations() {
    let mut world = setup();
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        push_reserved_world_command(entities, |_| StatusCode::InvalidHandle);
        scope.commit();
    }
    assert_eq!(flush_core_commands(&mut world), StatusCode::InvalidHandle);
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn flush_panic_releases_current_and_pending_mutation_reservations() {
    let mut world = setup();
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let first = reserve(&mut scope);
        let second = reserve(&mut scope);
        push_reserved_world_command(first, |_| panic!("spawn failed"));
        push_reserved_world_command(second, |_| panic!("pending spawn must not run"));
        scope.commit();
    }
    let failure = catch_unwind(AssertUnwindSafe(|| flush_core_commands(&mut world)));
    assert_eq!(failure.unwrap_err().downcast_ref::<&str>(), Some(&"spawn failed"));
    assert_eq!(world.alive_count(), 0);
    assert!(take_commands().is_empty());
    assert!(!is_deferred());
}

#[test]
fn aborting_commands_releases_reservations_inside_a_live_scope() {
    let mut world = setup();
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        push_reserved_world_command(entities, |_| panic!("discarded mutation"));
        abort_core_commands(scope.world());
        assert_eq!(scope.world().alive_count(), 0);
    }
    assert!(!is_deferred());
    assert!(take_commands().is_empty());
    assert!(take_leaked_reserved_roots().is_empty());
}

#[test]
fn clearing_commands_without_a_world_leaks_and_records_reservations() {
    let mut world = setup();
    let entities = {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        push_reserved_world_command(entities.clone(), |_| panic!("discarded mutation"));
        clear_commands();
        assert_eq!(scope.world().alive_count() as usize, entities.len());
        entities
    };
    assert!(!is_deferred());
    assert!(take_commands().is_empty());
    assert_eq!(take_leaked_reserved_roots(), entities);
}

#[test]
fn stale_target_cancels_mutation_without_touching_a_reused_entity() {
    let mut world = setup();
    let replacement;
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        assert!(scope.world().release_reserved_entity(entities[0]));
        replacement = scope.world().spawn();
        assert_eq!(replacement.index(), entities[0].index());
        push_reserved_world_command(entities, |_| panic!("stale target mutation"));
        scope.commit();
    }
    assert_eq!(flush_core_commands(&mut world), StatusCode::EntityDead);
    assert!(world.is_alive(replacement));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn a_queued_node_root_reports_its_dimension_only_in_the_buffer_world() {
    let mut world = setup();
    let mut other = World::new();
    let foreign = other.reserve_entity();
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        let root = entities[0];
        let child = entities[1];
        push_command(CoreCommand::World(
            WorldCommand::new(entities, |_| panic!("discarded spawn")).with_node_dimension(root, 2),
        ));

        assert_eq!(pending_node_dimension(scope.world(), root), Some(2));
        assert!(is_pending_node_root(scope.world(), root));
        assert_eq!(pending_node_dimension(scope.world(), child), None);
        assert_eq!(foreign, root);
        assert_eq!(pending_node_dimension(&other, foreign), None);
    }
    assert_eq!(world.alive_count(), 0);
    assert!(take_commands().is_empty());
}

#[test]
fn already_materialized_target_is_preserved_when_its_mutation_is_rejected() {
    let mut world = setup();
    let materialized;
    {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let entities = reserve(&mut scope);
        materialized = entities[0];
        scope.world().flush_reserved_entity(materialized);
        push_reserved_world_command(entities, |_| panic!("materialized target mutation"));
        scope.commit();
    }
    assert_eq!(flush_core_commands(&mut world), StatusCode::InvalidArgument);
    assert!(world.is_alive(materialized));
    assert_eq!(world.alive_count(), 1);
}
