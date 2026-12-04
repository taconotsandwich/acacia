use alloc::borrow::ToOwned;
use core::any::TypeId;

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world_access::WorldAccess;

use super::*;

struct DynamicCounterSystem {
    access: Access,
}

impl DynamicCounterSystem {
    fn new() -> Self {
        let mut access = Access::new();
        access.add_resource_write(TypeId::of::<Counter>());
        Self { access }
    }
}

impl System for DynamicCounterSystem {
    fn name(&self) -> &str {
        "dynamic-counter"
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, world: WorldAccess<'_>) {
        world.get_resource_mut::<Counter>().expect("counter resource").value += 1;
    }

    fn initialize(&mut self, _world: &mut World) {}
}

#[test]
fn boxed_system_can_be_upserted_by_key() {
    let mut schedule = Schedule::new();
    let key = ScheduleNodeKey::new(7, 11);
    schedule.upsert_boxed_system(
        Phase::Update,
        key,
        "dynamic",
        ExecutionPlacement::AnyWorker,
        Box::new(DynamicCounterSystem::new()),
    );
    schedule.upsert_boxed_system(
        Phase::Update,
        key,
        "dynamic",
        ExecutionPlacement::AnyWorker,
        Box::new(DynamicCounterSystem::new()),
    );

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 1);
}

#[test]
fn managed_constraint_prefix_can_be_rebuilt_without_stale_edges() {
    let mut schedule = Schedule::new();
    schedule.add_exclusive_system_to_set(Phase::Update, "managed::first", |world| {
        world.resource_mut::<Log>().entries.push("first".to_owned());
    });
    schedule.add_exclusive_system_to_set(Phase::Update, "managed::second", |world| {
        world.resource_mut::<Log>().entries.push("second".to_owned());
    });
    schedule.configure_set_order(Phase::Update, "managed::first", "managed::second");
    schedule.clear_set_ordering_with_prefix(Phase::Update, "managed::");
    schedule.configure_set_order(Phase::Update, "managed::second", "managed::first");

    let mut world = World::new();
    world.insert_resource(Log { entries: Vec::new() });
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Log>().entries, ["second", "first"]);
}

#[test]
fn clearing_ordering_prefix_removes_crossing_edges_and_preserves_unrelated_edges() {
    for (before, after, removed) in [
        ("managed::first", "native::second", true),
        ("native::first", "managed::second", true),
        ("native::first", "native::second", false),
    ] {
        let mut schedule = Schedule::new();
        for label in [after, before] {
            schedule.add_exclusive_system_to_set(Phase::Update, label, move |world| {
                world.resource_mut::<Log>().entries.push(label.to_owned());
            });
        }
        schedule.configure_set_order(Phase::Update, before, after);

        let mut world = World::new();
        world.insert_resource(Log { entries: Vec::new() });
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Log>().entries, [before, after]);

        world.resource_mut::<Log>().entries.clear();
        schedule.clear_set_ordering_with_prefix(Phase::Update, "managed::");
        schedule.run_once(&mut world);
        let expected = if removed { [after, before] } else { [before, after] };
        assert_eq!(world.resource::<Log>().entries, expected, "{before} -> {after}");
    }
}

#[test]
fn removing_an_absent_node_preserves_pending_system_initialization() {
    for phase in [Phase::Update, Phase::LateUpdate] {
        let mut schedule = Schedule::new();
        schedule.add_system(Phase::Update, |mut counter: ResMut<Counter>| counter.value += 1);
        assert!(!schedule.remove_node(phase, ScheduleNodeKey::new(19, 23)));

        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 1);
    }
}
