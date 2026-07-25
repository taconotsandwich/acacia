use super::*;

#[test]
fn allocator_and_structural_allocation_access_build_scheduler_edge() {
    let mut first = Access::new();
    first.add_entity_allocator_write();
    first.add_world_structural_allocation_write();

    let mut second = Access::new();
    second.add_entity_allocator_write();
    second.add_world_structural_allocation_write();

    let graph = SystemGraph::build(&[&first, &second], &[false, false]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
}

#[test]
fn set_ordering_edges_cover_all_systems_in_ordered_sets() {
    let mut executor = PhaseExecutor::new();
    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "C");

    let make_system = || {
        Box::new(InitCountingSystem::new(
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
        )) as Box<dyn System>
    };
    executor.add_system_to_set("A", make_system());
    executor.add_system_to_set("A", make_system());
    executor.add_system_to_set("B", make_system());
    executor.add_system_to_set("C", make_system());
    executor.add_system_to_set("B", make_system());

    let edges = executor.set_ordering_edges();

    assert_eq!(edges, vec![(0, 2), (0, 4), (1, 2), (1, 4), (2, 3), (4, 3)]);
}

#[test]
fn exclusive_systems_honor_set_ordering() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("C", Box::new(move |_| log.lock().unwrap().push("C")));
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("B", Box::new(move |_| log.lock().unwrap().push("B")));
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("A", Box::new(move |_| log.lock().unwrap().push("A")));
    }

    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "C");
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*log.lock().unwrap(), vec!["A", "B", "C"]);
}

#[test]
fn world_exclusive_defaults_to_phase_tail() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system(Box::new(LoggingSystem::new("native-a", log.clone())));
    {
        let log = log.clone();
        executor.add_exclusive_system(Box::new(move |_| {
            log.lock().unwrap().push("exclusive");
        }));
    }
    executor.add_system(Box::new(LoggingSystem::new("native-b", log.clone())));

    executor.initialize(&mut world);
    executor.run(&mut world);

    let log = log.lock().unwrap();
    assert_eq!(log.len(), 3);
    assert!(log[..2].contains(&"native-a"));
    assert!(log[..2].contains(&"native-b"));
    assert_eq!(log[2], "exclusive");
}

#[test]
fn set_ordering_crosses_native_and_exclusive_nodes() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system_to_set("C", Box::new(LoggingSystem::new("C", log.clone())));
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("B", Box::new(move |_| log.lock().unwrap().push("B")));
    }
    executor.add_system_to_set("A", Box::new(LoggingSystem::new("A", log.clone())));
    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "C");

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*log.lock().unwrap(), vec!["A", "B", "C"]);
}

#[test]
fn world_exclusive_tail_flushes_all_declared_commands() {
    fn spawn(mut commands: Commands) {
        commands.spawn_empty();
    }

    let observed = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system(Box::new(spawn.into_system()));
    {
        let observed = observed.clone();
        executor.add_exclusive_system(Box::new(move |world| {
            observed.lock().unwrap().push(world.alive_count());
        }));
    }
    executor.add_system(Box::new(spawn.into_system()));
    {
        let observed = observed.clone();
        executor.add_exclusive_system(Box::new(move |world| {
            observed.lock().unwrap().push(world.alive_count());
        }));
    }

    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*observed.lock().unwrap(), vec![2, 2]);
    assert_eq!(world.alive_count(), 2);
}

#[test]
#[should_panic(expected = "cycle detected in system set ordering constraints")]
fn mixed_kind_set_cycle_is_rejected_during_initialization() {
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set(
        "A",
        Box::new(LoggingSystem::new("A", Arc::new(Mutex::new(Vec::new())))),
    );
    executor.add_exclusive_system_to_set("B", Box::new(|_| {}));
    executor.configure_set_order("A", "B");
    executor.configure_set_order("B", "A");

    executor.initialize(&mut world);
}

#[test]
fn placements_and_access_modes_share_set_ordering() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system_to_set(
        "worker-a",
        Box::new(LoggingSystem::new("parallel-a", log.clone())),
    );
    executor.add_schedule_thread_system_to_set(
        "schedule-thread",
        Box::new(LoggingSystem::new("serial", log.clone())),
    );
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set(
            "world-exclusive",
            Box::new(move |_| log.lock().unwrap().push("exclusive")),
        );
    }
    executor.add_system_to_set(
        "worker-b",
        Box::new(LoggingSystem::new("parallel-b", log.clone())),
    );

    executor.configure_set_order("worker-a", "schedule-thread");
    executor.configure_set_order("schedule-thread", "world-exclusive");
    executor.configure_set_order("world-exclusive", "worker-b");
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        vec!["parallel-a", "serial", "exclusive", "parallel-b"]
    );
}

#[test]
fn explicitly_ordered_world_exclusive_observes_only_predecessor_commands() {
    fn spawn(mut commands: Commands) {
        commands.spawn_empty();
    }

    let observed = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set("before", Box::new(spawn.into_system()));
    {
        let observed = observed.clone();
        executor.add_exclusive_system_to_set(
            "barrier",
            Box::new(move |world| {
                observed.lock().unwrap().push(world.alive_count());
            }),
        );
    }
    executor.add_system_to_set("after", Box::new(spawn.into_system()));
    executor.configure_set_order("before", "barrier");
    executor.configure_set_order("barrier", "after");
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*observed.lock().unwrap(), vec![1]);
    assert_eq!(world.alive_count(), 2);
}
