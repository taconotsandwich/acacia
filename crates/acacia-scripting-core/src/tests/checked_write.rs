use acacia_core::engine::EntityBits;
use core::cell::Cell;

use acacia_core::Entity;
use acacia_ecs::World;

use super::{
    read_component_noted, read_component_with, read_resource_with, write_component, write_component_noted,
    write_component_overlay, write_component_with_status, write_resource, write_resource_with_status,
};
use crate::error_buffer::{peek_last_error, set_last_error};
use crate::ffi::world_ptr::enter_world;
use crate::script_commands;
use crate::status::StatusCode;

const COUNTER_OVERLAY: &str = "test.checked_write.counter";
const SETTINGS_OVERLAY: &str = "test.checked_write.settings";
const MISSING_COMPONENT: &str = "counter component not found";
const MISSING_RESOURCE: &str = "settings resource not found";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counter {
    value: i32,
    max: i32,
}

impl acacia_ecs::Component for Counter {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "TestCheckedWriteCounter"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Settings {
    volume: i32,
    limit: i32,
}

impl acacia_ecs::Resource for Settings {}

#[derive(Debug, PartialEq, Eq)]
enum WriteError {
    Negative(i32),
    ExceedsMax { next: i32, max: i32 },
}

impl core::fmt::Display for WriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Negative(value) => write!(f, "value {value} must be non-negative"),
            Self::ExceedsMax { next, max } => write!(f, "value {next} exceeds max {max}"),
        }
    }
}

fn check_add(current: &Counter, delta: i32) -> Result<i32, WriteError> {
    let next = current.value + delta;
    if next < 0 {
        return Err(WriteError::Negative(next));
    }
    if next > current.max {
        return Err(WriteError::ExceedsMax { next, max: current.max });
    }
    Ok(delta)
}

fn apply_add(target: &mut Counter, delta: i32) {
    target.value += delta;
}

fn check_set_volume(current: &Settings, next: i32) -> Result<i32, WriteError> {
    if next < 0 {
        return Err(WriteError::Negative(next));
    }
    if next > current.limit {
        return Err(WriteError::ExceedsMax {
            next,
            max: current.limit,
        });
    }
    Ok(next)
}

fn apply_set_volume(target: &mut Settings, next: i32) {
    target.volume = next;
}

fn map_error(error: &WriteError) -> StatusCode {
    match error {
        WriteError::Negative(_) => StatusCode::InvalidArgument,
        WriteError::ExceedsMax { .. } => StatusCode::NotReady,
    }
}

fn reset_thread_state() {
    while script_commands::is_deferred() {
        script_commands::exit_deferred();
    }
    script_commands::end_script_overlay();
    script_commands::clear_commands();
    set_last_error("");
}

struct DeferredGuard;

impl DeferredGuard {
    fn enter() -> Self {
        script_commands::begin_script_overlay();
        script_commands::enter_deferred();
        Self
    }
}

impl Drop for DeferredGuard {
    fn drop(&mut self) {
        script_commands::exit_deferred();
        script_commands::end_script_overlay();
        script_commands::clear_commands();
    }
}

fn world_with_counter() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Counter>("Counter");
    let entity = world.spawn();
    world.add_component(entity, Counter { value: 2, max: 10 });
    world.insert_resource(Settings { volume: 3, limit: 10 });
    (world, entity)
}

#[test]
fn immediate_component_write_checks_and_applies() {
    reset_thread_state();
    let (mut world, entity) = world_with_counter();

    enter_world(&mut world, |_scope| {
        assert_eq!(
            write_component(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, 4),
                apply_add,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            read_component_with(entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
            Ok(Counter { value: 6, max: 10 })
        );

        assert_eq!(
            write_component(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, -9),
                apply_add,
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "value -3 must be non-negative");
        assert_eq!(
            write_component_with_status(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, 9),
                apply_add,
                map_error,
            ),
            StatusCode::NotReady
        );
        assert_eq!(peek_last_error(), "value 15 exceeds max 10");
        assert_eq!(
            read_component_with(entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
            Ok(Counter { value: 6, max: 10 })
        );
    })
    .unwrap();
    assert_eq!(world.get_component::<Counter>(entity).unwrap().value, 6);
}

#[test]
fn immediate_resource_write_checks_and_applies() {
    reset_thread_state();
    let (mut world, _entity) = world_with_counter();

    enter_world(&mut world, |_scope| {
        assert_eq!(
            write_resource(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| check_set_volume(current, 7),
                apply_set_volume,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
            Ok(Settings { volume: 7, limit: 10 })
        );

        assert_eq!(
            write_resource(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| check_set_volume(current, -1),
                apply_set_volume,
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "value -1 must be non-negative");
        assert_eq!(
            write_resource_with_status(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| check_set_volume(current, 12),
                apply_set_volume,
                map_error,
            ),
            StatusCode::NotReady
        );
        assert_eq!(peek_last_error(), "value 12 exceeds max 10");
        assert_eq!(
            read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
            Ok(Settings { volume: 7, limit: 10 })
        );
    })
    .unwrap();
    assert_eq!(world.get_resource::<Settings>().unwrap().volume, 7);
}

#[test]
fn deferred_component_write_uses_overlay_for_subsequent_reads_and_checks_then_flushes() {
    reset_thread_state();
    let (mut world, entity) = world_with_counter();

    let commands = enter_world(&mut world, |_scope| {
        let _deferred = DeferredGuard::enter();

        assert_eq!(
            write_component(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, 5),
                apply_add,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            read_component_with(entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
            Ok(Counter { value: 7, max: 10 })
        );

        assert_eq!(
            write_component_with_status(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, 4),
                apply_add,
                map_error,
            ),
            StatusCode::NotReady
        );
        assert_eq!(peek_last_error(), "value 11 exceeds max 10");
        assert_eq!(
            read_component_with(entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
            Ok(Counter { value: 7, max: 10 })
        );

        assert_eq!(
            write_component(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, 3),
                apply_add,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            read_component_with(entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
            Ok(Counter { value: 10, max: 10 })
        );

        script_commands::take_commands()
    })
    .unwrap();

    assert_eq!(commands.len(), 2);
    assert_eq!(world.get_component::<Counter>(entity).unwrap().value, 2);
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
    assert_eq!(world.get_component::<Counter>(entity).unwrap().value, 10);
}

#[test]
fn deferred_resource_write_uses_overlay_for_subsequent_reads_and_checks_then_flushes() {
    reset_thread_state();
    let (mut world, _entity) = world_with_counter();

    let commands = enter_world(&mut world, |_scope| {
        let _deferred = DeferredGuard::enter();

        assert_eq!(
            write_resource(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| Ok::<_, WriteError>(current.volume + 4),
                apply_set_volume,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
            Ok(Settings { volume: 7, limit: 10 })
        );

        assert_eq!(
            write_resource_with_status(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| check_set_volume(current, current.volume + 4),
                apply_set_volume,
                map_error,
            ),
            StatusCode::NotReady
        );
        assert_eq!(peek_last_error(), "value 11 exceeds max 10");
        assert_eq!(
            read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
            Ok(Settings { volume: 7, limit: 10 })
        );

        assert_eq!(
            write_resource(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| check_set_volume(current, current.volume + 2),
                apply_set_volume,
            ),
            StatusCode::Ok
        );
        assert_eq!(
            read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
            Ok(Settings { volume: 9, limit: 10 })
        );

        script_commands::take_commands()
    })
    .unwrap();

    assert_eq!(commands.len(), 2);
    assert_eq!(world.get_resource::<Settings>().unwrap().volume, 3);
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
    assert_eq!(world.get_resource::<Settings>().unwrap().volume, 9);
}

#[test]
fn deferred_error_leaves_overlay_and_queue_empty() {
    reset_thread_state();
    let (mut world, entity) = world_with_counter();

    enter_world(&mut world, |_scope| {
        let _deferred = DeferredGuard::enter();

        assert_eq!(
            write_component(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, -5),
                apply_add,
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            script_commands::overlay_get_value::<Counter>(entity, COUNTER_OVERLAY),
            None
        );

        assert_eq!(
            write_resource(
                SETTINGS_OVERLAY,
                MISSING_RESOURCE,
                |current: &Settings| check_set_volume(current, -2),
                apply_set_volume,
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            script_commands::overlay_get_value::<Settings>(Entity::PLACEHOLDER, SETTINGS_OVERLAY),
            None
        );

        assert!(script_commands::take_commands().is_empty());
    })
    .unwrap();
}

#[test]
fn dead_entity_and_missing_targets_and_unbound_world_return_errors() {
    reset_thread_state();
    let (mut world, _entity) = world_with_counter();
    let dead = world.spawn();
    assert!(world.despawn(dead));
    let bare = world.spawn();

    assert_eq!(
        read_component_with(bare, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
        Err(StatusCode::InternalError)
    );
    assert_eq!(peek_last_error(), "no world pointer set");
    assert_eq!(
        write_component(
            bare,
            COUNTER_OVERLAY,
            MISSING_COMPONENT,
            |current: &Counter| check_add(current, 1),
            apply_add,
        ),
        StatusCode::InternalError
    );
    assert_eq!(
        read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
        Err(StatusCode::InternalError)
    );
    assert_eq!(
        write_resource(
            SETTINGS_OVERLAY,
            MISSING_RESOURCE,
            |current: &Settings| check_set_volume(current, 1),
            apply_set_volume,
        ),
        StatusCode::InternalError
    );

    let mut empty_world = World::new();
    empty_world.register_component::<Counter>("Counter");
    let empty_entity = empty_world.spawn();
    let dead_in_empty = empty_world.spawn();
    assert!(empty_world.despawn(dead_in_empty));

    for deferred in [false, true] {
        enter_world(&mut empty_world, |_scope| {
            let _guard = deferred.then(DeferredGuard::enter);

            assert_eq!(
                read_component_with(dead_in_empty, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
                Err(StatusCode::EntityDead)
            );
            assert_eq!(peek_last_error(), "entity is not alive");
            assert_eq!(
                write_component(
                    dead_in_empty,
                    COUNTER_OVERLAY,
                    MISSING_COMPONENT,
                    |current: &Counter| check_add(current, 1),
                    apply_add,
                ),
                StatusCode::EntityDead
            );

            assert_eq!(
                read_component_with(empty_entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
                Err(StatusCode::ComponentNotFound)
            );
            assert_eq!(peek_last_error(), MISSING_COMPONENT);
            assert_eq!(
                write_component(
                    empty_entity,
                    COUNTER_OVERLAY,
                    MISSING_COMPONENT,
                    |current: &Counter| check_add(current, 1),
                    apply_add,
                ),
                StatusCode::ComponentNotFound
            );

            assert_eq!(
                read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
                Err(StatusCode::InternalError)
            );
            assert_eq!(peek_last_error(), MISSING_RESOURCE);
            assert_eq!(
                write_resource(
                    SETTINGS_OVERLAY,
                    MISSING_RESOURCE,
                    |current: &Settings| check_set_volume(current, 1),
                    apply_set_volume,
                ),
                StatusCode::InternalError
            );
        })
        .unwrap();
    }
}

#[test]
fn deferred_component_write_skips_entity_despawned_before_flush() {
    reset_thread_state();
    let (mut world, entity) = world_with_counter();

    let commands = enter_world(&mut world, |_scope| {
        let _deferred = DeferredGuard::enter();
        assert_eq!(
            write_component(
                entity,
                COUNTER_OVERLAY,
                MISSING_COMPONENT,
                |current: &Counter| check_add(current, 1),
                apply_add,
            ),
            StatusCode::Ok
        );
        script_commands::take_commands()
    })
    .unwrap();

    assert!(world.despawn(entity));
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
}

#[test]
fn read_ignores_stale_overlay_outside_deferred_dispatch() {
    reset_thread_state();
    let (mut world, entity) = world_with_counter();

    enter_world(&mut world, |_scope| {
        script_commands::begin_script_overlay();
        script_commands::overlay_record_value(entity, COUNTER_OVERLAY, Counter { value: 9, max: 10 });
        script_commands::overlay_record_value(Entity::PLACEHOLDER, SETTINGS_OVERLAY, Settings { volume: 9, limit: 10 });

        assert_eq!(
            read_component_with(entity, COUNTER_OVERLAY, MISSING_COMPONENT, Counter::clone),
            Ok(Counter { value: 2, max: 10 })
        );
        assert_eq!(
            read_resource_with(SETTINGS_OVERLAY, MISSING_RESOURCE, Settings::clone),
            Ok(Settings { volume: 3, limit: 10 })
        );
        script_commands::end_script_overlay();
    })
    .unwrap();
}

thread_local! {
    static CLONES: Cell<u32> = const { Cell::new(0) };
}

struct Tracked(i32);

impl Clone for Tracked {
    fn clone(&self) -> Self {
        CLONES.with(|clones| clones.set(clones.get() + 1));
        Self(self.0)
    }
}

impl acacia_ecs::Component for Tracked {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "TestCheckedWriteTracked"
    }
}

impl acacia_ecs::Resource for Tracked {}

const TRACKED_OVERLAY: &str = "test.checked_write.tracked";
const MISSING_TRACKED: &str = "tracked component not found";

fn add_tracked(entity: Entity, delta: i32) -> StatusCode {
    write_component(
        entity,
        TRACKED_OVERLAY,
        MISSING_TRACKED,
        |current: &Tracked| {
            if current.0 + delta < 0 {
                return Err("below zero");
            }
            Ok(delta)
        },
        |target, delta| target.0 += delta,
    )
}

fn read_tracked(entity: Entity) -> Result<i32, StatusCode> {
    read_component_with(entity, TRACKED_OVERLAY, MISSING_TRACKED, |tracked: &Tracked| tracked.0)
}

fn world_with_tracked() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Tracked>("Tracked");
    let entity = world.spawn();
    world.add_component(entity, Tracked(2));
    CLONES.with(|clones| clones.set(0));
    (world, entity)
}

#[test]
fn a_dispatch_clones_a_component_only_for_its_first_accepted_write() {
    reset_thread_state();
    let (mut world, entity) = world_with_tracked();
    let clones = || CLONES.with(Cell::get);

    let commands = enter_world(&mut world, |_scope| {
        assert_eq!(read_tracked(entity), Ok(2));
        assert_eq!(add_tracked(entity, 1), StatusCode::Ok);
        let _deferred = DeferredGuard::enter();
        assert_eq!(read_tracked(entity), Ok(3));
        assert_eq!(add_tracked(entity, -4), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "below zero");
        assert_eq!(clones(), 0);

        assert_eq!(add_tracked(entity, 1), StatusCode::Ok);
        assert_eq!(clones(), 1);
        assert_eq!(add_tracked(entity, 2), StatusCode::Ok);
        assert_eq!(
            write_component_overlay(entity, TRACKED_OVERLAY, MISSING_TRACKED, |tracked: &mut Tracked| {
                tracked.0 += 10;
                tracked.0
            }),
            Ok(16)
        );
        assert_eq!(read_tracked(entity), Ok(16));
        assert_eq!(clones(), 1);
        script_commands::take_commands()
    })
    .unwrap();

    assert_eq!(commands.len(), 2);
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
    assert_eq!(world.get_component::<Tracked>(entity).unwrap().0, 6);
}

#[test]
fn a_noted_write_hands_over_its_value_and_clones_nothing() {
    reset_thread_state();
    let (mut world, entity) = world_with_tracked();
    let read_noted = |noted: Option<i32>| {
        read_component_noted(
            entity,
            TRACKED_OVERLAY,
            MISSING_TRACKED,
            || noted,
            |tracked: &Tracked| tracked.0,
        )
    };
    let set = |value: i32, noted: &mut Option<i32>| {
        write_component_noted(
            entity,
            TRACKED_OVERLAY,
            MISSING_TRACKED,
            |_: &Tracked| if value < 0 { Err("below zero") } else { Ok(value) },
            |target, value| target.0 = value,
            |value| *noted = Some(*value),
        )
    };

    let commands = enter_world(&mut world, |_scope| {
        let mut noted = None;
        assert_eq!(set(4, &mut noted), StatusCode::Ok);
        assert_eq!((noted, read_tracked(entity)), (None, Ok(4)));
        assert_eq!(read_noted(Some(8)), Ok(4));

        let _deferred = DeferredGuard::enter();
        assert_eq!(set(-1, &mut noted), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "below zero");
        assert_eq!(noted, None);
        assert_eq!(set(9, &mut noted), StatusCode::Ok);
        assert_eq!((noted, read_tracked(entity)), (Some(9), Ok(4)));
        assert_eq!(read_noted(noted), Ok(9));
        assert_eq!(read_noted(None), Ok(4));
        script_commands::take_commands()
    })
    .unwrap();

    assert_eq!(commands.len(), 1);
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
    assert_eq!(world.get_component::<Tracked>(entity).unwrap().0, 9);
    assert_eq!(CLONES.with(Cell::get), 0);
}

#[test]
fn a_dispatch_clones_a_resource_only_for_its_first_accepted_write() {
    reset_thread_state();
    let mut world = World::new();
    world.insert_resource(Tracked(2));
    CLONES.with(|clones| clones.set(0));
    let clones = || CLONES.with(Cell::get);
    let read = || read_resource_with(TRACKED_OVERLAY, MISSING_TRACKED, |tracked: &Tracked| tracked.0);
    let add = |delta: i32| {
        write_resource(
            TRACKED_OVERLAY,
            MISSING_TRACKED,
            |current: &Tracked| {
                if current.0 + delta < 0 {
                    Err("below zero")
                } else {
                    Ok(delta)
                }
            },
            |target, delta| target.0 += delta,
        )
    };

    let commands = enter_world(&mut world, |_scope| {
        assert_eq!(read(), Ok(2));
        assert_eq!(add(1), StatusCode::Ok);
        let _deferred = DeferredGuard::enter();
        assert_eq!(read(), Ok(3));
        assert_eq!(add(-4), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "below zero");
        assert_eq!(clones(), 0);

        assert_eq!(add(1), StatusCode::Ok);
        assert_eq!(add(2), StatusCode::Ok);
        assert_eq!(read(), Ok(6));
        assert_eq!(clones(), 1);
        script_commands::take_commands()
    })
    .unwrap();

    assert_eq!(commands.len(), 2);
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
    assert_eq!(world.get_resource::<Tracked>().unwrap().0, 6);
}
