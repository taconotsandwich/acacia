use super::*;
use crate::authority::components::{Health, Velocity};
use crate::authority::validator::{ValidationStats, ValidatorRegistry};
use crate::core::net::ConnectionId;
use acacia_ecs::{LocalTransform3D, World};
use glam::Vec3;

fn world_with_defaults() -> World {
    let mut w = World::new();
    w.register_component::<NetworkOwner>("NetworkOwner");
    w.register_component::<LocalTransform3D>("LocalTransform3D");
    w.register_component::<Velocity>("Velocity");
    w.register_component::<Health>("Health");
    w.insert_resource({
        let mut r = ValidatorRegistry::new();
        register_default_validators(&mut r);
        r
    });
    w.insert_resource(ValidationBaseline::new());
    w.insert_resource(ValidationStats::default());
    w
}

#[test]
fn validation_skips_unowned_entities() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, LocalTransform3D::identity());
    // First tick to populate the baseline.
    run_validation_once(&mut w, 1.0 / 60.0);
    // No NetworkOwner -> no baseline recorded.
    let bl = w.resource::<ValidationBaseline>();
    assert_eq!(bl.len(), 0);
}

#[test]
fn first_tick_seeds_baseline_no_clamping() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, NetworkOwner(ConnectionId(1)));
    w.add_component(e, LocalTransform3D::identity());
    // First tick: no baseline yet, system records the current value
    // and skips validation.
    run_validation_once(&mut w, 1.0 / 60.0);
    let bl = w.resource::<ValidationBaseline>();
    let stored = bl.get_typed::<LocalTransform3D>(e).expect("baseline set");
    assert_eq!(stored.position, Vec3::ZERO);
    let stats = w.resource::<ValidationStats>();
    assert_eq!(stats.baselines_seeded, 1);
}

#[test]
fn speed_hack_rejected_to_baseline() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, NetworkOwner(ConnectionId(1)));
    w.add_component(e, LocalTransform3D::identity());

    // Tick 1: seeds baseline at origin.
    run_validation_once(&mut w, 1.0 / 60.0);

    // Teleport: 100m in 1ms. 50 m/s * 0.001s = 0.05 m allowed.
    if let Some(t) = w.get_component_mut::<LocalTransform3D>(e) {
        t.position = Vec3::new(100.0, 0.0, 0.0);
    }
    run_validation(&mut w, 0.001, 50.0, 100.0, 1000.0);

    // Validator rejects -> position restored to baseline (ZERO).
    let after = w.get_component::<LocalTransform3D>(e).expect("present");
    assert_eq!(after.position, Vec3::ZERO);
    let stats = w.resource::<ValidationStats>();
    assert_eq!(stats.rejected, 1);
}

#[test]
fn health_negative_clamped_to_zero() {
    let mut w = world_with_defaults();
    let e = w.spawn();
    w.add_component(e, NetworkOwner(ConnectionId(1)));
    w.add_component(e, Health::full(100.0));

    run_validation_once(&mut w, 1.0 / 60.0);

    if let Some(h) = w.get_component_mut::<Health>(e) {
        h.current = -10.0;
    }
    run_validation_once(&mut w, 1.0 / 60.0);
    let after = w.get_component::<Health>(e).expect("present");
    assert_eq!(after.current, 0.0);
    assert_eq!(after.max, 100.0);
    let stats = w.resource::<ValidationStats>();
    assert_eq!(stats.clamped, 1);
}
