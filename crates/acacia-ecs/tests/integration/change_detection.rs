use acacia_ecs::component::{Health, Position, Velocity};
use acacia_ecs::query::filter::{Added, Changed};
use acacia_ecs::resource::Resource;
use acacia_ecs::schedule::{Phase, Schedule};
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::world::World;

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
    fn mutate_health(mut query: Query<&mut Health>) {
        for h in query.iter_mut() {
            h.hp = 999;
        }
    }

    fn detect_changed(query: Query<&Health, Changed<Health>>, mut counter: ResMut<Counter>) {
        for _h in query.iter() {
            counter.value += 1;
        }
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    // Clear initial added bits so we start clean.
    world.clear_change_bits();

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
fn clearing_one_consumer_does_not_affect_another() {
    fn mutate_health(mut query: Query<&mut Health>) {
        for h in query.iter_mut() {
            h.hp = 42;
        }
    }

    fn first_reader(query: Query<&Health, Changed<Health>>, mut log: ResMut<Log>) {
        let mut count = 0;
        for _h in query.iter() {
            count += 1;
        }
        log.entries.push(format!("first_reader:{}", count));
    }

    fn second_reader(query: Query<&Health, Changed<Health>>, mut log: ResMut<Log>) {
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
    // sequentially. Both readers should see the change because per-consumer
    // clearing only clears that consumer's bitset after it runs.
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, mutate_health);
    schedule.add_system_to_set(Phase::Update, "First", first_reader);
    schedule.add_system_to_set(Phase::Update, "Second", second_reader);
    schedule.configure_set_order(Phase::Update, "First", "Second");

    // Clear all bits so the initial spawn/insert added bits don't interfere.
    world.clear_change_bits();

    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(
        log.entries,
        vec!["first_reader:1", "second_reader:1"],
        "both readers should see the changed entity; clearing first_reader's bits must not affect second_reader"
    );
}

// ---------------------------------------------------------------------------
// Test 3: Changed<T> sees mutations and then stops after clearing
// ---------------------------------------------------------------------------

#[test]
fn changed_filter_cleared_after_system_runs() {
    fn mutate_health(mut query: Query<&mut Health>) {
        for h in query.iter_mut() {
            h.hp += 1;
        }
    }

    fn count_changed(query: Query<&Health, Changed<Health>>, mut counter: ResMut<Counter>) {
        for _h in query.iter() {
            counter.value += 1;
        }
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    // Clear initial bits.
    world.clear_change_bits();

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
// Test 4: Added<T> filter with per-consumer tracking
// ---------------------------------------------------------------------------

#[test]
fn added_filter_per_consumer_isolation() {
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

    fn first_added_reader(query: Query<&Position, Added<Position>>, mut log: ResMut<Log>) {
        let mut count = 0;
        for _pos in query.iter() {
            count += 1;
        }
        log.entries.push(format!("first_added:{}", count));
    }

    fn second_added_reader(query: Query<&Position, Added<Position>>, mut log: ResMut<Log>) {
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

    // Spawn the entity via a system in EarlyUpdate so that added bits are set
    // for all registered consumers (the schedule initializes systems first).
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
        "both consumers should see the newly added entity"
    );
}

// ---------------------------------------------------------------------------
// Test 5: After clearing, a consumer no longer sees the change
// ---------------------------------------------------------------------------

#[test]
fn consumer_sees_nothing_on_second_run_without_new_changes() {
    fn mutate_once(mut query: Query<&mut Health>, counter: ResMut<Counter>) {
        if counter.value == 0 {
            for h in query.iter_mut() {
                h.hp = 42;
            }
        }
    }

    fn detect_changed(query: Query<&Health, Changed<Health>>, mut counter: ResMut<Counter>) {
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

    // Clear initial bits after schedule is initialized.
    world.clear_change_bits();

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
    fn mutate_in_early(mut query: Query<&mut Health>) {
        for h in query.iter_mut() {
            h.hp += 10;
        }
    }

    fn count_changed_in_update(
        query: Query<&Health, Changed<Health>>,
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

    world.clear_change_bits();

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
    fn mutate_in_early(mut query: Query<&mut Health>) {
        for h in query.iter_mut() {
            h.hp = 1;
        }
    }

    fn detect_in_update(query: Query<&Health, Changed<Health>>, mut log: ResMut<Log>) {
        for _h in query.iter() {
            log.entries.push("update_saw_change".to_string());
        }
    }

    fn detect_in_late(query: Query<&Health, Changed<Health>>, mut log: ResMut<Log>) {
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
    world.clear_change_bits();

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
