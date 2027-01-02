use acacia_core::engine::EntityBits;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use glam::Vec3;

use super::*;
use crate::core::net::ConnectionId;
use crate::interest::visibility::InterestVisibility;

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

    assert_eq!(first.client_revision(client), replacement.client_revision(client));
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

    let registered = tracker.client_revision(c).unwrap();
    for cycle in 0..10 {
        // Move entity inside radius.
        tracker.update_position(e, Vec3::new(10.0, 0.0, 0.0));
        tracker.tick(&w);
        assert_eq!(tracker.client_set(c).collect::<Vec<_>>(), [e], "cycle {cycle}");
        assert_eq!(tracker.client_revision(c), Some(registered + cycle * 2 + 1));

        // Move entity outside radius.
        tracker.update_position(e, Vec3::new(1000.0, 0.0, 0.0));
        tracker.tick(&w);
        assert_eq!(tracker.client_set(c).count(), 0, "cycle {cycle}");
        assert_eq!(tracker.client_revision(c), Some(registered + cycle * 2 + 2));
    }
}

#[test]
fn untracking_an_entity_drops_it_from_every_set_at_the_next_update() {
    let mut tracker = InterestTracker::new(InterestConfig::new(50.0));
    let w = world();
    let clients = [conn(1), conn(2)];
    let (kept, dropped) = (entity(1), entity(2));
    for client in clients {
        tracker.add_client(client);
        tracker.set_view_origin(client, Vec3::ZERO);
    }
    tracker.track_entity(kept, Vec3::ZERO);
    tracker.track_entity(dropped, Vec3::ZERO);
    tracker.tick(&w);
    for client in clients {
        assert_eq!(tracker.client_set(client).count(), 2);
    }

    tracker.untrack(dropped);
    tracker.tick(&w);
    for client in clients {
        assert_eq!(tracker.client_set(client).collect::<Vec<_>>(), [kept]);
    }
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
    let behind_wall: VisibilityPredicate = Arc::new(|_world, _entity, _conn| false);
    tracker
        .rules_mut()
        .set_entity_override(e, InterestVisibility::Custom(behind_wall));

    tracker.tick(&w);
    assert_eq!(
        tracker.client_set(c).count(),
        0,
        "entity behind wall must not be relevant"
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
    tracker.rules_mut().set_entity_override(e, InterestVisibility::Always);

    tracker.tick(&w);
    assert_eq!(
        tracker.client_set(c).collect::<Vec<_>>(),
        [e],
        "Always entity must be relevant regardless of distance"
    );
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
        .set_entity_override(e, InterestVisibility::OwnerOnly);
    tracker.rules_mut().set_owner(e, owner);

    tracker.tick(&w);
    assert_eq!(
        tracker.client_set(owner).collect::<Vec<_>>(),
        [e],
        "owner must see entity"
    );
    assert_eq!(
        tracker.client_set(other).count(),
        0,
        "other client must not see OwnerOnly entity"
    );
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
        .set_entity_override(e, InterestVisibility::TeamOnly(team_a));
    tracker.rules_mut().set_entity_team(e, team_a);
    tracker.rules_mut().set_conn_team(c_a, team_a);
    // c_b has no team assigned.

    tracker.tick(&w);
    assert_eq!(
        tracker.client_set(c_a).collect::<Vec<_>>(),
        [e],
        "team-a client must see entity"
    );
    assert_eq!(
        tracker.client_set(c_b).count(),
        0,
        "non-team client must not see TeamOnly entity"
    );
}

// -----------------------------------------------------------------------
// Three-phase update shape.
//
// These tests exercise the three-phase API directly (plan_update ->
// resolve_custom -> apply_update) to hold the shape that keeps the
// `net_interest` system's tracker and world borrows apart, which is what
// keeps it free of Stacked-Borrows UB. The convenience `tick(&world)` wrapper exists for ergonomic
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
    let predicate: VisibilityPredicate = Arc::new(move |_world, _e, _c| {
        obs.store(pm.load(Ordering::SeqCst), Ordering::SeqCst);
        true
    });
    tracker
        .rules_mut()
        .set_entity_override(e, InterestVisibility::Custom(predicate));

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

    assert_eq!(
        tracker.client_set(c).collect::<Vec<_>>(),
        [e],
        "predicate returned true; entity must be relevant"
    );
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

    let predicate: VisibilityPredicate = Arc::new(move |world, _entity, _conn| {
        // The predicate is `true` only if the world contains the
        // spawned entity. If the restructure passed an empty world
        // by mistake, this would return `false` and the entity
        // would not be relevant.
        world.is_alive(world_entity)
    });
    tracker
        .rules_mut()
        .set_entity_override(e, InterestVisibility::Custom(predicate));

    let plan = tracker.plan_update();
    let resolved = plan.resolve_custom(&w);
    tracker.apply_update(resolved);

    assert_eq!(
        tracker.client_set(c).collect::<Vec<_>>(),
        [e],
        "Custom predicate must receive the same &World we passed to resolve_custom"
    );
}
