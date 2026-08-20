use super::*;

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
