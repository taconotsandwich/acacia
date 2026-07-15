use super::*;

#[test]
fn single_system_runs() {
    fn increment(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, increment);
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 1);
}

#[test]
fn multiple_systems_same_phase() {
    fn add_one(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }
    fn add_ten(mut counter: ResMut<Counter>) {
        counter.value += 10;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, add_one);
    schedule.add_system(Phase::Update, add_ten);
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 11);
}

#[test]
fn systems_in_different_phases_run_in_order() {
    fn early(mut log: ResMut<Log>) {
        log.entries.push("early".to_string());
    }
    fn update(mut log: ResMut<Log>) {
        log.entries.push("update".to_string());
    }
    fn late(mut log: ResMut<Log>) {
        log.entries.push("late".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::LateUpdate, late);
    schedule.add_system(Phase::EarlyUpdate, early);
    schedule.add_system(Phase::Update, update);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["early", "update", "late"]);
}

#[test]
fn commands_flush_after_phase() {
    fn spawn_entity(mut cmds: Commands) {
        cmds.spawn_empty();
    }

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, spawn_entity);
    schedule.run_once(&mut world);

    assert_eq!(world.alive_count(), 1);
}

#[test]
fn commands_only_spawners_are_serialized_by_allocator_access() {
    fn spawn_a(mut cmds: Commands) {
        for _ in 0..128 {
            cmds.spawn_empty();
        }
    }
    fn spawn_b(mut cmds: Commands) {
        for _ in 0..128 {
            cmds.spawn_empty();
        }
    }

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, spawn_a);
    schedule.add_system(Phase::Update, spawn_b);

    schedule.run_once(&mut world);

    assert_eq!(world.alive_count(), 256);
}

#[test]
fn schedule_run_once_full_frame() {
    fn sys(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, sys);

    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 1);

    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 2);
}

#[test]
fn system_with_commands_insert() {
    fn spawn_with_health(mut cmds: Commands) {
        let e = cmds.spawn_empty();
        cmds.insert(e, Health { hp: 42 });
    }

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, spawn_with_health);
    schedule.run_once(&mut world);

    assert_eq!(world.alive_count(), 1);
    let mut found = false;
    world.query_each::<&Health, ()>(|h| {
        assert_eq!(h.hp, 42);
        found = true;
    });
    assert!(found);
}

#[test]
fn event_swap_at_frame_start() {
    use crate::event::Event;

    struct MyEvent(u32);
    impl Event for MyEvent {}

    fn send_event_system(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    world.register_event::<MyEvent>();
    world.send_event(MyEvent(42));

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, send_event_system);

    schedule.run_once(&mut world);
    let events = world.read_events::<MyEvent>().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, 42);
}

#[test]
fn three_set_ordering() {
    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }
    fn sys_c(mut log: ResMut<Log>) {
        log.entries.push("C".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "C", sys_c);
    schedule.add_system_to_set(Phase::Update, "A", sys_a);
    schedule.add_system_to_set(Phase::Update, "B", sys_b);
    schedule.configure_set_order(Phase::Update, "A", "B");
    schedule.configure_set_order(Phase::Update, "B", "C");
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["A", "B", "C"]);
}

#[test]
fn add_system_after_run_once_works() {
    fn add_one(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }
    fn add_ten(mut counter: ResMut<Counter>) {
        counter.value += 10;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, add_one);
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 1);

    schedule.add_system(Phase::Update, add_ten);
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 12);
}

#[test]
fn keyed_schedule_nodes_replace_and_remove_after_initialization() {
    fn add_one(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }
    fn add_ten(mut counter: ResMut<Counter>) {
        counter.value += 10;
    }

    let key = ScheduleNodeKey::new(12, 34);
    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    let mut schedule = Schedule::new();
    schedule.upsert_system(
        Phase::Update,
        key,
        "dynamic",
        ExecutionPlacement::ScheduleThread,
        add_one,
    );
    schedule.run_once(&mut world);

    schedule.upsert_system(
        Phase::Update,
        key,
        "dynamic",
        ExecutionPlacement::ScheduleThread,
        add_ten,
    );
    schedule.run_once(&mut world);
    assert!(schedule.remove_node(Phase::Update, key));
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 11);
}

#[test]
fn adding_new_set_after_run_once_preserves_existing_set_order() {
    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }
    fn sys_c(mut log: ResMut<Log>) {
        log.entries.push("C".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "A", sys_a);
    schedule.add_system_to_set(Phase::Update, "B", sys_b);
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, vec!["A", "B"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.add_system_to_set(Phase::Update, "C", sys_c);
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, vec!["A", "B", "C"]);
}

#[test]
fn configure_set_order_after_run_once_rebuilds_schedule() {
    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "B", sys_b);
    schedule.add_system_to_set(Phase::Update, "A", sys_a);
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, vec!["B", "A"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.configure_set_order(Phase::Update, "A", "B");
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Log>().entries, vec!["A", "B"]);
}

#[test]
fn set_ordering_is_enforced_for_disjoint_parallel_systems() {
    fn log() -> &'static std::sync::Mutex<Vec<&'static str>> {
        static LOG: std::sync::OnceLock<std::sync::Mutex<Vec<&'static str>>> =
            std::sync::OnceLock::new();
        LOG.get_or_init(|| std::sync::Mutex::new(Vec::new()))
    }

    fn sys_a() {
        std::thread::sleep(std::time::Duration::from_millis(20));
        log().lock().expect("log lock poisoned").push("A");
    }
    fn sys_b() {
        log().lock().expect("log lock poisoned").push("B");
    }

    log().lock().expect("log lock poisoned").clear();

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "A", sys_a);
    schedule.add_system_to_set(Phase::Update, "B", sys_b);
    schedule.configure_set_order(Phase::Update, "A", "B");
    schedule.run_once(&mut world);

    let entries = log().lock().expect("log lock poisoned").clone();
    assert_eq!(entries, vec!["A", "B"]);
}

#[test]
fn default_set_ordering_participates_in_set_toposort() {
    fn sys_default(mut log: ResMut<Log>) {
        log.entries.push("default".to_string());
    }
    fn sys_named(mut log: ResMut<Log>) {
        log.entries.push("named".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "Named", sys_named);
    schedule.add_system(Phase::Update, sys_default);
    schedule.configure_set_order(Phase::Update, "", "Named");
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Log>().entries, vec!["default", "named"]);
}

#[allow(dead_code)]
fn _assert_res_used(_r: Res<Counter>) {}
#[allow(dead_code)]
fn _assert_position_used(_p: &Position) {}

// -- Typed SystemSet tests ------------------------------------------------

struct SetA;
impl SystemSet for SetA {
    fn label() -> &'static str {
        "SetA"
    }
}

struct SetB;
impl SystemSet for SetB {
    fn label() -> &'static str {
        "SetB"
    }
}

struct SetC;
impl SystemSet for SetC {
    fn label() -> &'static str {
        "SetC"
    }
}

#[test]
fn typed_set_add_system_in_set() {
    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_in_set::<SetB, _>(Phase::Update, sys_b);
    schedule.add_system_in_set::<SetA, _>(Phase::Update, sys_a);
    schedule.configure_set_order_typed::<SetA, SetB>(Phase::Update);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["A", "B"]);
}

#[test]
fn typed_set_three_set_ordering() {
    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }
    fn sys_c(mut log: ResMut<Log>) {
        log.entries.push("C".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_in_set::<SetC, _>(Phase::Update, sys_c);
    schedule.add_system_in_set::<SetA, _>(Phase::Update, sys_a);
    schedule.add_system_in_set::<SetB, _>(Phase::Update, sys_b);
    schedule.configure_set_order_typed::<SetA, SetB>(Phase::Update);
    schedule.configure_set_order_typed::<SetB, SetC>(Phase::Update);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["A", "B", "C"]);
}

#[test]
fn typed_set_in_set_builder() {
    use crate::schedule::set::IntoSystemConfig;

    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_config(Phase::Update, sys_b.in_set::<SetB>());
    schedule.add_system_config(Phase::Update, sys_a.in_set::<SetA>());
    schedule.configure_set_order_typed::<SetA, SetB>(Phase::Update);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["A", "B"]);
}

#[test]
fn typed_set_interop_with_string_sets() {
    fn sys_typed(mut log: ResMut<Log>) {
        log.entries.push("typed".to_string());
    }
    fn sys_string(mut log: ResMut<Log>) {
        log.entries.push("string".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_in_set::<SetA, _>(Phase::Update, sys_typed);
    schedule.add_system_to_set(Phase::Update, "SetB", sys_string);
    schedule.configure_set_order(Phase::Update, SetA::label(), "SetB");
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["typed", "string"]);
}

#[test]
fn typed_set_mixed_ordering() {
    fn sys_a(mut log: ResMut<Log>) {
        log.entries.push("A".to_string());
    }
    fn sys_b(mut log: ResMut<Log>) {
        log.entries.push("B".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_in_set::<SetB, _>(Phase::Update, sys_b);
    schedule.add_system_to_set(Phase::Update, "SetA", sys_a);
    schedule.configure_set_order(Phase::Update, "SetA", SetB::label());
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["A", "B"]);
}
