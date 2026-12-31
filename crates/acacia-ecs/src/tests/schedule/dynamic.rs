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

#[test]
fn frame_end_system_to_set_honors_post_render_order_and_runs_on_unrendered_frames() {
    fn log_signals(world: &mut World) {
        world.resource_mut::<Log>().entries.push("signals".to_owned());
    }
    fn log_after(world: &mut World) {
        world.resource_mut::<Log>().entries.push("after".to_owned());
    }

    let mut schedule = Schedule::new();
    schedule.add_exclusive_system_to_set(Phase::PostRender, "after", log_after);
    schedule.add_frame_end_system_to_set("signals", log_signals);
    schedule.configure_set_order(Phase::PostRender, "signals", "after");

    let mut world = World::new();
    world.insert_resource(Log { entries: Vec::new() });

    schedule.run_frame(&mut world, FrameExecution::UpdateOnly);
    assert!(world.resource::<Log>().entries.is_empty());

    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["signals"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["signals", "after"]);
}

fn log_readback(world: &mut World) {
    world.resource_mut::<Log>().entries.push("readback".to_owned());
}

fn log_release(world: &mut World) {
    world.resource_mut::<Log>().entries.push("release".to_owned());
}

#[test]
fn unrendered_frame_end_runs_frame_end_sets_in_configured_order() {
    let mut schedule = Schedule::new();
    schedule.add_frame_end_system_to_set("release", log_release);
    schedule.add_frame_end_system_to_set("readback", log_readback);
    schedule.configure_set_order(Phase::PostRender, "readback", "release");

    let mut world = World::new();
    world.insert_resource(Log { entries: Vec::new() });

    // Before the schedule first runs.
    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["readback", "release"]);

    // After an update-only frame.
    world.resource_mut::<Log>().entries.clear();
    schedule.run_frame(&mut world, FrameExecution::UpdateOnly);
    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["readback", "release"]);

    // A frame that renders runs them in the same order.
    world.resource_mut::<Log>().entries.clear();
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["readback", "release"]);
}

#[test]
fn unrendered_frame_end_keeps_an_order_set_through_a_post_render_set() {
    fn log_draw(world: &mut World) {
        world.resource_mut::<Log>().entries.push("draw".to_owned());
    }

    let mut schedule = Schedule::new();
    schedule.add_frame_end_system_to_set("release", log_release);
    schedule.add_exclusive_system_to_set(Phase::PostRender, "draw", log_draw);
    schedule.add_frame_end_system_to_set("readback", log_readback);
    schedule.configure_set_order(Phase::PostRender, "readback", "draw");
    schedule.configure_set_order(Phase::PostRender, "draw", "release");

    let mut world = World::new();
    world.insert_resource(Log { entries: Vec::new() });

    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["readback", "release"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.run_frame(&mut world, FrameExecution::UpdateOnly);
    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["readback", "release"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["readback", "draw", "release"]);
}

#[test]
fn upsert_frame_end_system_replaces_in_place_and_removes_with_post_render_node() {
    fn log_before(world: &mut World) {
        world.resource_mut::<Log>().entries.push("before".to_owned());
    }
    fn log_first(world: &mut World) {
        world.resource_mut::<Log>().entries.push("first".to_owned());
    }
    fn log_second(world: &mut World) {
        world.resource_mut::<Log>().entries.push("second".to_owned());
    }
    fn log_third(world: &mut World) {
        world.resource_mut::<Log>().entries.push("third".to_owned());
    }
    fn log_tail(world: &mut World) {
        world.resource_mut::<Log>().entries.push("tail".to_owned());
    }
    fn log_after_set(world: &mut World) {
        world.resource_mut::<Log>().entries.push("after_set".to_owned());
    }

    let key = ScheduleNodeKey::new(41, 43);
    let mut schedule = Schedule::new();
    schedule.add_exclusive_system_to_set(Phase::PostRender, "after_set", log_after_set);
    schedule.add_frame_end_system(log_before);
    schedule.upsert_frame_end_system(key, "keyed_signals", log_first);
    schedule.add_frame_end_system(log_tail);
    schedule.configure_set_order(Phase::PostRender, "keyed_signals", "after_set");
    schedule.upsert_frame_end_system(key, "keyed_signals", log_second);
    schedule.upsert_frame_end_system(key, "keyed_signals", log_third);

    let mut world = World::new();
    world.insert_resource(Log { entries: Vec::new() });

    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["before", "third", "tail"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.run_once(&mut world);
    {
        let entries = &world.resource::<Log>().entries;
        assert_eq!(entries.iter().filter(|entry| entry.as_str() == "third").count(), 1);
        let third_pos = entries.iter().position(|entry| entry == "third").unwrap();
        let after_pos = entries.iter().position(|entry| entry == "after_set").unwrap();
        assert!(third_pos < after_pos);
    }

    // Removing the same key in another phase leaves the PostRender frame-end entry intact.
    schedule.upsert_exclusive_system(Phase::Update, key, "other", |_| {});
    assert!(schedule.remove_node(Phase::Update, key));
    world.resource_mut::<Log>().entries.clear();
    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["before", "third", "tail"]);

    // Removing the PostRender node removes the frame-end entry too.
    assert!(schedule.remove_node(Phase::PostRender, key));
    world.resource_mut::<Log>().entries.clear();
    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["before", "tail"]);
}

#[test]
fn upserting_plain_post_render_node_removes_prior_frame_end_entry() {
    fn log_frame_end(world: &mut World) {
        world.resource_mut::<Log>().entries.push("frame_end".to_owned());
    }
    fn log_exclusive(world: &mut World) {
        world.resource_mut::<Log>().entries.push("exclusive".to_owned());
    }
    fn log_declared(mut log: ResMut<Log>) {
        log.entries.push("declared".to_owned());
    }

    let key = ScheduleNodeKey::new(47, 53);
    let mut schedule = Schedule::new();
    schedule.upsert_frame_end_system(key, "signals", log_frame_end);
    // Upserting the same key in another phase keeps the PostRender frame-end entry.
    schedule.upsert_exclusive_system(Phase::Update, key, "other", |_| {});

    let mut world = World::new();
    world.insert_resource(Log { entries: Vec::new() });
    world.insert_resource(Counter { value: 0 });
    schedule.end_unrendered_frame(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["frame_end"]);

    // Replacing the PostRender node with a plain exclusive system drops the frame-end entry.
    schedule.upsert_exclusive_system(Phase::PostRender, key, "signals", log_exclusive);
    world.resource_mut::<Log>().entries.clear();
    schedule.end_unrendered_frame(&mut world);
    assert!(
        world.resource::<Log>().entries.is_empty(),
        "stale frame_end entry must not run after upsert_exclusive_system",
    );
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["exclusive"]);

    // Replacing with a declared or boxed PostRender system also drops the frame-end entry.
    schedule.upsert_frame_end_system(key, "signals", log_frame_end);
    schedule.upsert_system(
        Phase::PostRender,
        key,
        "signals",
        ExecutionPlacement::AnyWorker,
        log_declared,
    );
    world.resource_mut::<Log>().entries.clear();
    schedule.end_unrendered_frame(&mut world);
    assert!(
        world.resource::<Log>().entries.is_empty(),
        "stale frame_end entry must not run after upsert_system",
    );
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, ["declared"]);

    schedule.upsert_frame_end_system(key, "signals", log_frame_end);
    schedule.upsert_boxed_system(
        Phase::PostRender,
        key,
        "signals",
        ExecutionPlacement::AnyWorker,
        Box::new(DynamicCounterSystem::new()),
    );
    world.resource_mut::<Log>().entries.clear();
    schedule.end_unrendered_frame(&mut world);
    assert!(
        world.resource::<Log>().entries.is_empty(),
        "stale frame_end entry must not run after upsert_boxed_system",
    );
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 1);
}
