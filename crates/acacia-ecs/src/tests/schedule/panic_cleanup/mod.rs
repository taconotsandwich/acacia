use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use crate::{Phase, Resource, Schedule, World};

use super::*;

#[derive(Default)]
struct CleanupCount(usize);

impl Resource for CleanupCount {}

#[derive(Default)]
struct FixedStateObservedByCleanup(Option<bool>);

impl Resource for FixedStateObservedByCleanup {}

fn increment_cleanup_count(world: &mut World) {
    world.resource_mut::<CleanupCount>().0 += 1;
}

fn observe_fixed_state(world: &mut World) {
    let in_fixed_update = world.resource::<FixedTimestep>().in_fixed_update;
    world.resource_mut::<FixedStateObservedByCleanup>().0 = Some(in_fixed_update);
}

#[test]
fn schedule_runs_registered_cleanup_and_preserves_the_root_panic() {
    let mut world = World::new();
    world.insert_resource(CleanupCount::default());
    let mut cleanup = SchedulePanicCleanup::default();
    cleanup.register(increment_cleanup_count);
    cleanup.register(increment_cleanup_count);
    world.insert_resource(cleanup);
    let mut schedule = Schedule::new();
    schedule.add_exclusive_system(Phase::Update, |_| panic!("root schedule panic"));

    let panic = catch_unwind(AssertUnwindSafe(|| schedule.run_once(&mut world)))
        .expect_err("schedule must resume the system panic");

    assert_eq!(world.resource::<CleanupCount>().0, 1);
    assert_eq!(
        panic.downcast_ref::<&str>().copied(),
        Some("root schedule panic")
    );
}

#[test]
fn schedule_clears_fixed_update_state_before_cleanup() {
    let mut world = World::new();
    let mut fixed = FixedTimestep::new();
    fixed.delta_secs = fixed.fixed_delta_secs;
    world.insert_resource(fixed);
    world.insert_resource(FixedStateObservedByCleanup::default());
    let mut cleanup = SchedulePanicCleanup::default();
    cleanup.register(observe_fixed_state);
    world.insert_resource(cleanup);
    let mut schedule = Schedule::new();
    schedule.add_exclusive_system(Phase::FixedUpdate, |_| panic!("fixed panic"));

    let result = catch_unwind(AssertUnwindSafe(|| schedule.run_once(&mut world)));

    assert!(result.is_err());
    assert!(!world.resource::<FixedTimestep>().in_fixed_update);
    assert_eq!(
        world.resource::<FixedStateObservedByCleanup>().0,
        Some(false)
    );
}
