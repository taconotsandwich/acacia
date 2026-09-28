use core::alloc::Layout;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::component::{Health, Position, Velocity};
use acacia_ecs::query::filter::{Added, Changed};
use acacia_ecs::resource::Resource;
use acacia_ecs::schedule::{Phase, Schedule};
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::world::World;
use acacia_ecs::{Active, ChangeReader, IncludeInactive};

// ---------------------------------------------------------------------------
// Shared test resources
// ---------------------------------------------------------------------------

struct Counter {
    value: u32,
}
impl Resource for Counter {}

struct Log {
    entries: Vec<String>,
}
impl Resource for Log {}

// ---------------------------------------------------------------------------
// Test 1: System in a later phase sees changes from an earlier phase
// ---------------------------------------------------------------------------

#[test]
fn later_phase_sees_earlier_phase_changes() {
    let _test_context = crate::test_context();
    fn mutate_health(mut query: Query<&mut Health, Active>) {
        for h in query.iter_mut() {
            h.hp = 999;
        }
    }

    fn detect_changed(
        query: Query<&Health, Active, Changed<Health>>,
        mut counter: ResMut<Counter>,
    ) {
        for _h in query.iter() {
            counter.value += 1;
        }
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, mutate_health);
    schedule.add_system(Phase::Update, detect_changed);
    schedule.run_once(&mut world);

    assert_eq!(
        world.resource::<Counter>().value,
        1,
        "system in Update phase should see Changed<Health> from EarlyUpdate"
    );
}

// ---------------------------------------------------------------------------
// Test 2: Clearing one system's bits does not affect another system's bits
// ---------------------------------------------------------------------------

#[test]
fn one_reader_does_not_advance_another() {
    let _test_context = crate::test_context();
    fn mutate_health(mut query: Query<&mut Health, Active>) {
        for h in query.iter_mut() {
            h.hp = 42;
        }
    }

    fn first_reader(query: Query<&Health, Active, Changed<Health>>, mut log: ResMut<Log>) {
        let mut count = 0;
        for _h in query.iter() {
            count += 1;
        }
        log.entries.push(format!("first_reader:{}", count));
    }

    fn second_reader(query: Query<&Health, Active, Changed<Health>>, mut log: ResMut<Log>) {
        let mut count = 0;
        for _h in query.iter() {
            count += 1;
        }
        log.entries.push(format!("second_reader:{}", count));
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    // Use a system in EarlyUpdate to mutate, and two readers in Update ordered
    // sequentially. Each system owns an independent cursor.
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, mutate_health);
    schedule.add_system_to_set(Phase::Update, "First", first_reader);
    schedule.add_system_to_set(Phase::Update, "Second", second_reader);
    schedule.configure_set_order(Phase::Update, "First", "Second");

    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(
        log.entries,
        vec!["first_reader:1", "second_reader:1"],
        "both readers should see the changed entity independently"
    );
}

// ---------------------------------------------------------------------------
// Test 3: Changed<T> sees mutations and then stops after clearing
// ---------------------------------------------------------------------------

#[test]
fn changed_filter_cursor_advances_after_system_runs() {
    let _test_context = crate::test_context();
    fn mutate_health(mut query: Query<&mut Health, Active>) {
        for h in query.iter_mut() {
            h.hp += 1;
        }
    }

    fn count_changed(query: Query<&Health, Active, Changed<Health>>, mut counter: ResMut<Counter>) {
        for _h in query.iter() {
            counter.value += 1;
        }
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::EarlyUpdate, "Mutate", mutate_health);
    schedule.add_system_to_set(Phase::Update, "Count", count_changed);

    // Frame 1: mutation in EarlyUpdate, detection in Update.
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 1);

    // Frame 2: no new mutation (mutate_health runs again but the health value
    // changes once more). count_changed should see this new change.
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 2);
}

// ---------------------------------------------------------------------------
// Test 4: Added<T> filter with independent readers
// ---------------------------------------------------------------------------

#[test]
fn added_filter_reader_isolation() {
    let _test_context = crate::test_context();
    use acacia_ecs::command::Commands;

    fn spawn_entity(mut cmds: Commands) {
        let e = cmds.spawn_empty();
        cmds.insert(
            e,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
    }

    fn first_added_reader(query: Query<&Position, Active, Added<Position>>, mut log: ResMut<Log>) {
        let mut count = 0;
        for _pos in query.iter() {
            count += 1;
        }
        log.entries.push(format!("first_added:{}", count));
    }

    fn second_added_reader(query: Query<&Position, Active, Added<Position>>, mut log: ResMut<Log>) {
        let mut count = 0;
        for _pos in query.iter() {
            count += 1;
        }
        log.entries.push(format!("second_added:{}", count));
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    // Spawn in EarlyUpdate after both reader cursors have been initialized.
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, spawn_entity);
    schedule.add_system_to_set(Phase::Update, "First", first_added_reader);
    schedule.add_system_to_set(Phase::Update, "Second", second_added_reader);
    schedule.configure_set_order(Phase::Update, "First", "Second");
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(
        log.entries,
        vec!["first_added:1", "second_added:1"],
        "both readers should see the newly added entity"
    );
}

// ---------------------------------------------------------------------------
// Test 5: An advanced reader no longer sees the change
// ---------------------------------------------------------------------------

#[test]
fn reader_sees_nothing_on_second_run_without_new_changes() {
    let _test_context = crate::test_context();
    fn mutate_once(mut query: Query<&mut Health, Active>, counter: ResMut<Counter>) {
        if counter.value == 0 {
            for h in query.iter_mut() {
                h.hp = 42;
            }
        }
    }

    fn detect_changed(
        query: Query<&Health, Active, Changed<Health>>,
        mut counter: ResMut<Counter>,
    ) {
        for _h in query.iter() {
            counter.value += 1;
        }
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, mutate_once);
    schedule.add_system(Phase::Update, detect_changed);

    // Frame 1: mutate_once fires (counter is 0), detect_changed sees it.
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 1);

    // Frame 2: mutate_once does NOT fire (counter is 1), no new mutations.
    schedule.run_once(&mut world);
    assert_eq!(
        world.resource::<Counter>().value,
        1,
        "counter should not increment when no new changes occurred"
    );
}

// ---------------------------------------------------------------------------
// Test 6: Multiple entities, multiple archetypes with Changed<T>
// ---------------------------------------------------------------------------

#[test]
fn changed_across_multiple_archetypes() {
    let _test_context = crate::test_context();
    fn mutate_in_early(mut query: Query<&mut Health, Active>) {
        for h in query.iter_mut() {
            h.hp += 10;
        }
    }

    fn count_changed_in_update(
        query: Query<&Health, Active, Changed<Health>>,
        mut counter: ResMut<Counter>,
    ) {
        for _h in query.iter() {
            counter.value += 1;
        }
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    // Archetype 1: Health only
    let e1 = world.spawn();
    world.insert(e1, Health { hp: 10 });

    // Archetype 2: Health + Position
    let e2 = world.spawn();
    world.insert(e2, Health { hp: 20 });
    world.insert(
        e2,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );

    // Archetype 3: Health + Velocity
    let e3 = world.spawn();
    world.insert(e3, Health { hp: 30 });
    world.insert(
        e3,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, mutate_in_early);
    schedule.add_system(Phase::Update, count_changed_in_update);
    schedule.run_once(&mut world);

    assert_eq!(
        world.resource::<Counter>().value,
        3,
        "all three entities across different archetypes should be detected as changed"
    );
}

// ---------------------------------------------------------------------------
// Test 7: Cross-phase visibility with three phases
// ---------------------------------------------------------------------------

#[test]
fn three_phase_change_propagation() {
    let _test_context = crate::test_context();
    fn mutate_in_early(mut query: Query<&mut Health, Active>) {
        for h in query.iter_mut() {
            h.hp = 1;
        }
    }

    fn detect_in_update(query: Query<&Health, Active, Changed<Health>>, mut log: ResMut<Log>) {
        for _h in query.iter() {
            log.entries.push("update_saw_change".to_string());
        }
    }

    fn detect_in_late(query: Query<&Health, Active, Changed<Health>>, mut log: ResMut<Log>) {
        for _h in query.iter() {
            log.entries.push("late_saw_change".to_string());
        }
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, mutate_in_early);
    schedule.add_system(Phase::Update, detect_in_update);
    schedule.add_system(Phase::LateUpdate, detect_in_late);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(
        log.entries,
        vec!["update_saw_change", "late_saw_change"],
        "both Update and LateUpdate systems should see the change from EarlyUpdate"
    );
}

#[test]
fn direct_typed_mutable_access_is_observable() {
    let _test_context = crate::test_context();
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Health { hp: 100 });
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.get_component_mut::<Health>(entity).unwrap().hp = 50;

    let mut changed = Vec::new();
    world.query_each_tracked::<(Entity, &Health), Active, Changed<Health>>(
        &mut reader,
        |(changed_entity, health)| changed.push((changed_entity, health.hp)),
    );
    assert_eq!(changed, vec![(entity, 50)]);
}

#[test]
fn direct_dynamic_mutable_access_is_observable() {
    let _test_context = crate::test_context();
    let mut world = World::new();
    let type_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        type_id,
        Layout::new::<u32>(),
        None,
        None,
        "DynamicHealth",
    );
    let first = world.spawn();
    world
        .add_component_by_id(first, type_id, &10u32.to_ne_bytes())
        .unwrap();
    let second = world.spawn();
    world
        .add_component_by_id(second, type_id, &20u32.to_ne_bytes())
        .unwrap();

    let mut pointer_reader = ChangeReader::from_cursor(world.change_cursor());
    world
        .get_component_bytes_mut_by_id(first, type_id)
        .unwrap()
        .copy_from_slice(&11u32.to_ne_bytes());

    let pointer_changes: Vec<Entity> = world
        .iter_component_changes_by_id(type_id, world.change_read(&pointer_reader))
        .map(|change| change.entity)
        .collect();
    assert_eq!(pointer_changes, vec![first]);
    let read = world.change_read(&pointer_reader);
    pointer_reader.commit(read);

    let mut iterator_reader = ChangeReader::from_cursor(world.change_cursor());
    world.for_each_component_bytes_mut(type_id, IncludeInactive, |_entity, bytes| {
        let hp = u32::from_ne_bytes(bytes.try_into().expect("u32 row"));
        bytes.copy_from_slice(&(hp + 1).to_ne_bytes());
    });

    let mut iterator_changes: Vec<Entity> = world
        .iter_component_changes_by_id(type_id, world.change_read(&iterator_reader))
        .map(|change| change.entity)
        .collect();
    iterator_changes.sort_by_key(|entity| entity.index());
    assert_eq!(iterator_changes, vec![first, second]);
    let read = world.change_read(&iterator_reader);
    iterator_reader.commit(read);
}

#[test]
fn structural_move_preserves_retained_change_and_marks_only_new_component_added() {
    let _test_context = crate::test_context();
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    let cursor = world.change_cursor();
    let mut changed_position_reader = ChangeReader::from_cursor(cursor);
    let mut added_position_reader = ChangeReader::from_cursor(cursor);
    let mut added_velocity_reader = ChangeReader::from_cursor(cursor);

    world.get_component_mut::<Position>(entity).unwrap().x = 4.0;
    world.insert(
        entity,
        Velocity {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut changed_positions = Vec::new();
    world.query_each_tracked::<Entity, Active, Changed<Position>>(
        &mut changed_position_reader,
        |changed_entity| changed_positions.push(changed_entity),
    );
    assert_eq!(changed_positions, vec![entity]);

    let mut added_positions = Vec::new();
    world.query_each_tracked::<Entity, Active, Added<Position>>(
        &mut added_position_reader,
        |added_entity| added_positions.push(added_entity),
    );
    assert!(added_positions.is_empty());

    let mut added_velocities = Vec::new();
    world.query_each_tracked::<Entity, Active, Added<Velocity>>(
        &mut added_velocity_reader,
        |added_entity| added_velocities.push(added_entity),
    );
    assert_eq!(added_velocities, vec![entity]);
}
