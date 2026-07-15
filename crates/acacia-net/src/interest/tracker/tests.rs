
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use glam::Vec3;

use super::*;
use crate::core::net::ConnectionId;
use crate::interest::relevancy::NetworkRelevancy;

fn entity(n: u32) -> Entity {
    Entity::new(n, 1)
}

fn conn(n: u64) -> ConnectionId {
    ConnectionId(n)
}

fn world() -> World {
    World::new()
}

#[test]
fn client_revision_changes_only_with_exact_relevancy_membership() {
    let mut tracker = InterestTracker::new(InterestConfig::new(50.0));
    let client = conn(1);
    let relevant = entity(7);
    tracker.add_client(client);
    assert_eq!(tracker.client_revision(client), Some(1));

    tracker.apply_update(ResolvedInterestUpdate {
        new_sets: HashMap::from([(client, HashSet::new())]),
    });
    assert_eq!(tracker.client_revision(client), Some(1));

    tracker.apply_update(ResolvedInterestUpdate {
        new_sets: HashMap::from([(client, HashSet::from([relevant]))]),
    });
    assert_eq!(tracker.client_revision(client), Some(2));

    tracker.apply_update(ResolvedInterestUpdate {
        new_sets: HashMap::from([(client, HashSet::from([relevant]))]),
    });
    assert_eq!(tracker.client_revision(client), Some(2));

    tracker.remove_client(client);
    assert_eq!(tracker.client_revision(client), None);

    tracker.add_client(client);
    assert_eq!(tracker.client_revision(client), Some(3));
}

#[test]
fn tracker_replacement_changes_the_client_source_token() {
    let client = conn(1);
    let mut first = InterestTracker::new(InterestConfig::new(50.0));
    first.add_client(client);
    let mut replacement = InterestTracker::new(InterestConfig::new(50.0));
    replacement.add_client(client);

    assert_eq!(
        first.client_revision(client),
        replacement.client_revision(client)
    );
    assert_ne!(
        first.client_source_token(client),
        replacement.client_source_token(client)
    );
}

#[test]
fn entity_enters_and_leaves_10_times() {
    let config = InterestConfig::new(50.0);
    let mut tracker = InterestTracker::new(config);
    let w = world();
    let c = conn(1);
    let e = entity(0);

    tracker.add_client(c);
    tracker.set_view_origin(c, Vec3::ZERO);
    tracker.track_entity(e, Vec3::new(1000.0, 0.0, 0.0));

    let mut spawns = 0usize;
    let mut despawns = 0usize;

    for cycle in 0..10 {
        // Move entity inside radius.
        tracker.update_position(e, Vec3::new(10.0, 0.0, 0.0));
        tracker.tick(&w);
        let s = tracker.drain_spawns();
        spawns += s.len();

        // Move entity outside radius.
        tracker.update_position(e, Vec3::new(1000.0, 0.0, 0.0));
        tracker.tick(&w);
        let d = tracker.drain_despawns();
        despawns += d.len();

        let _ = cycle;
    }

    assert_eq!(spawns, 10, "expected 10 spawn events, got {spawns}");
    assert_eq!(despawns, 10, "expected 10 despawn events, got {despawns}");
}

#[test]
fn queue_drains_preserve_pending_capacity() {
    let config = InterestConfig::new(50.0);
    let mut tracker = InterestTracker::new(config);
    tracker.spawn_queue.reserve(4);
    tracker.despawn_queue.reserve(4);
    let capacities = (
        tracker.spawn_queue.capacity(),
        tracker.despawn_queue.capacity(),
    );

    tracker.spawn_queue.push(SpawnMessage {
        conn: conn(1),
        entity: entity(1),
        payload: Vec::new(),
    });
    tracker.despawn_queue.push(DespawnMessage {
        conn: conn(1),
        entity: entity(1),
    });

    assert_eq!(tracker.drain_spawns().len(), 1);
    assert_eq!(tracker.drain_despawns().len(), 1);
    assert!(tracker.spawn_queue.is_empty());
    assert!(tracker.despawn_queue.is_empty());
    assert_eq!(tracker.spawn_queue.capacity(), capacities.0);
    assert_eq!(tracker.despawn_queue.capacity(), capacities.1);
}

#[test]
fn custom_predicate_excludes_entity() {
    let config = InterestConfig::new(100.0);
    let mut tracker = InterestTracker::new(config);
    let w = world();
    let c = conn(1);
    let e = entity(42);

    tracker.add_client(c);
    tracker.set_view_origin(c, Vec3::ZERO);
    tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

    // Predicate: always false ("behind wall").
    let behind_wall: RelevancyPredicate = Arc::new(|_world, _entity, _conn| false);
    tracker
        .rules_mut()
        .set_entity_override(e, NetworkRelevancy::Custom(behind_wall));

    tracker.tick(&w);
    let spawns = tracker.drain_spawns();
    assert!(
        spawns.is_empty(),
        "entity behind wall should not have spawned"
    );
}

#[test]
fn always_relevant_entity_outside_radius() {
    let config = InterestConfig::new(10.0);
    let mut tracker = InterestTracker::new(config);
    let w = world();
    let c = conn(1);
    let e = entity(5);

    tracker.add_client(c);
    tracker.set_view_origin(c, Vec3::ZERO);
    // Entity is far outside the interest radius.
    tracker.track_entity(e, Vec3::new(9999.0, 0.0, 0.0));
    tracker
        .rules_mut()
        .set_entity_override(e, NetworkRelevancy::AlwaysRelevant);

    tracker.tick(&w);
    let spawns = tracker.drain_spawns();
    assert_eq!(
        spawns.len(),
        1,
        "AlwaysRelevant entity must spawn regardless of distance"
    );
    assert_eq!(spawns[0].entity, e);
    assert_eq!(spawns[0].conn, c);
}

#[test]
fn owner_only_relevancy() {
    let config = InterestConfig::new(100.0);
    let mut tracker = InterestTracker::new(config);
    let w = world();
    let owner = conn(1);
    let other = conn(2);
    let e = entity(7);

    tracker.add_client(owner);
    tracker.add_client(other);
    tracker.set_view_origin(owner, Vec3::ZERO);
    tracker.set_view_origin(other, Vec3::ZERO);
    tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

    tracker
        .rules_mut()
        .set_entity_override(e, NetworkRelevancy::OwnerOnly);
    tracker.rules_mut().set_owner(e, owner);

    tracker.tick(&w);
    let spawns = tracker.drain_spawns();

    let owner_spawned = spawns.iter().any(|s| s.conn == owner && s.entity == e);
    let other_spawned = spawns.iter().any(|s| s.conn == other && s.entity == e);

    assert!(owner_spawned, "owner must see entity");
    assert!(!other_spawned, "other client must not see OwnerOnly entity");
}

#[test]
fn team_only_relevancy() {
    let config = InterestConfig::new(100.0);
    let mut tracker = InterestTracker::new(config);
    let w = world();
    let team_a = TeamId(1);
    let c_a = conn(1);
    let c_b = conn(2);
    let e = entity(9);

    tracker.add_client(c_a);
    tracker.add_client(c_b);
    tracker.set_view_origin(c_a, Vec3::ZERO);
    tracker.set_view_origin(c_b, Vec3::ZERO);
    tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

    tracker
        .rules_mut()
        .set_entity_override(e, NetworkRelevancy::TeamOnly(team_a));
    tracker.rules_mut().set_entity_team(e, team_a);
    tracker.rules_mut().set_conn_team(c_a, team_a);
    // c_b has no team assigned.

    tracker.tick(&w);
    let spawns = tracker.drain_spawns();

    let ca_spawned = spawns.iter().any(|s| s.conn == c_a && s.entity == e);
    let cb_spawned = spawns.iter().any(|s| s.conn == c_b && s.entity == e);

    assert!(ca_spawned, "team-a client must see entity");
    assert!(!cb_spawned, "non-team client must not see TeamOnly entity");
}

// -----------------------------------------------------------------------
// W10 correctness #8: three-phase update shape regression tests.
//
// These tests exercise the three-phase API directly (plan_update ->
// resolve_custom -> apply_update) to lock in the structural shape that
// removes the prior Stacked-Borrows UB at the `net_interest` system call
// site. The convenience `tick(&world)` wrapper exists for ergonomic
// standalone use; the production code path uses the explicit phases.
// -----------------------------------------------------------------------

/// Regression: the `Custom` predicate must run during phase 2
/// (`resolve_custom`) -- AFTER `plan_update` has returned and the
/// `&InterestTracker` borrow has been dropped. This is the property that
/// makes the restructure sound: the `&mut tracker` borrow needed by
/// phase 3 cannot overlap with the `&world` borrow needed by phase 2,
/// because each is held in a separate statement.
#[test]
fn interest_custom_predicate_evaluates_after_update_returns() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let config = InterestConfig::new(100.0);
    let mut tracker = InterestTracker::new(config);
    let w = world();
    let c = conn(11);
    let e = entity(123);

    tracker.add_client(c);
    tracker.set_view_origin(c, Vec3::ZERO);
    tracker.track_entity(e, Vec3::new(5.0, 0.0, 0.0));

    // The closure records the order in which it was invoked. We compare
    // against a counter that we bump at the boundary between phase 1
    // (plan_update) and phase 2 (resolve_custom). If the closure ran
    // during phase 1, the recorded value would be 0 (pre-bump). The
    // contract is that the closure only runs during phase 2, so the
    // recorded value must be >= 1.
    let phase_marker = Arc::new(AtomicUsize::new(0));
    let observed = Arc::new(AtomicUsize::new(0));
    let pm = phase_marker.clone();
    let obs = observed.clone();
    let predicate: RelevancyPredicate = Arc::new(move |_world, _e, _c| {
        obs.store(pm.load(Ordering::SeqCst), Ordering::SeqCst);
        true
    });
    tracker
        .rules_mut()
        .set_entity_override(e, NetworkRelevancy::Custom(predicate));

    // Phase 1: read-only.
    let plan = tracker.plan_update();
    assert_eq!(
        plan.pending_custom_len(),
        1,
        "plan_update must defer Custom predicate evaluation, not run it inline"
    );
    assert_eq!(
        observed.load(Ordering::SeqCst),
        0,
        "predicate must NOT have been invoked during plan_update"
    );

    // Boundary: tracker borrow is dead, world borrow not yet taken.
    phase_marker.store(1, Ordering::SeqCst);

    // Phase 2: resolve custom against &world.
    let resolved = plan.resolve_custom(&w);
    assert_eq!(
        observed.load(Ordering::SeqCst),
        1,
        "predicate must have been invoked during resolve_custom (after the \
             phase-1 borrow was dropped)"
    );

    // Phase 3: apply.
    tracker.apply_update(resolved);

    let spawns = tracker.drain_spawns();
    assert_eq!(
        spawns.len(),
        1,
        "predicate returned true; entity must spawn"
    );
    assert_eq!(spawns[0].conn, c);
    assert_eq!(spawns[0].entity, e);
}

/// Regression: a `Custom` predicate that observes shared `&World` state
/// still receives the same world the rest of the system sees. The
/// restructure must not silently swap in an empty / unrelated world.
#[test]
fn interest_custom_predicate_sees_real_world_in_phase_two() {
    let config = InterestConfig::new(100.0);
    let mut tracker = InterestTracker::new(config);
    let mut w = world();
    // Spawn a real entity in the world so the predicate has something
    // observable to confirm it received the right `&World`.
    let world_entity = w.spawn();

    let c = conn(7);
    let e = entity(123);

    tracker.add_client(c);
    tracker.set_view_origin(c, Vec3::ZERO);
    tracker.track_entity(e, Vec3::new(2.0, 0.0, 0.0));

    let predicate: RelevancyPredicate = Arc::new(move |world, _entity, _conn| {
        // The predicate is `true` only if the world contains the
        // spawned entity. If the restructure passed an empty world
        // by mistake, this would return `false` and the entity
        // would not spawn.
        world.is_alive(world_entity)
    });
    tracker
        .rules_mut()
        .set_entity_override(e, NetworkRelevancy::Custom(predicate));

    let plan = tracker.plan_update();
    let resolved = plan.resolve_custom(&w);
    tracker.apply_update(resolved);

    let spawns = tracker.drain_spawns();
    assert_eq!(
        spawns.len(),
        1,
        "Custom predicate must receive the same &World we passed to resolve_custom"
    );
}
