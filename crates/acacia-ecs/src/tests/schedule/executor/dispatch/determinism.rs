use core::panic::AssertUnwindSafe;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[cfg(feature = "parallel")]
use super::NamedTaskSystem;
use super::*;

#[cfg(feature = "parallel")]
#[test]
fn profiled_timings_preserve_segment_node_order() {
    fn barrier_step(_world: &mut World) {}

    let (late_done_tx, late_done_rx) = sync_channel(1);
    let late_done_rx = Arc::new(Mutex::new(late_done_rx));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    executor.add_system_to_set(
        "seg0",
        Box::new(NamedTaskSystem::new("seg0-first", move || {
            late_done_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .expect("late worker did not complete first");
        })),
    );
    executor.add_system_to_set(
        "seg0",
        Box::new(NamedTaskSystem::new("seg0-second", move || {
            late_done_tx.send(()).unwrap();
        })),
    );
    executor.add_exclusive_system_to_set("barrier", barrier_step);
    executor.add_system_to_set("seg1", Box::new(NamedTaskSystem::new("seg1-first", || {})));
    executor.add_system_to_set("seg1", Box::new(NamedTaskSystem::new("seg1-second", || {})));

    executor.configure_set_order("seg0", "barrier");
    executor.configure_set_order("barrier", "seg1");
    executor.initialize(&mut world);

    let timings = executor.run_profiled(&mut world);
    let names: Vec<&str> = timings.iter().map(|timing| timing.name.as_str()).collect();
    let exclusives: Vec<bool> = timings.iter().map(|timing| timing.exclusive).collect();

    assert_eq!(names[0], "seg0-first");
    assert_eq!(names[1], "seg0-second");
    assert!(names[2].ends_with("::barrier_step"));
    assert_eq!(names[3], "seg1-first");
    assert_eq!(names[4], "seg1-second");
    assert_eq!(exclusives, vec![false, false, true, false, false]);
    assert_ne!(timings[0].thread, 0);
    assert_ne!(timings[1].thread, 0);
    assert_eq!(timings[2].thread, 0);
}

#[cfg(all(feature = "parallel", feature = "profiler"))]
#[test]
fn worker_samples_absorb_in_node_order_without_dropping_caller_spans() {
    with_profiler_scope_enabled(|| {
        acacia_profiler::scope::set_frame_origin(std::time::Instant::now());
        {
            let _pre_existing = acacia_profiler::scope::ScopeGuard::new("pre-existing");
        }

        let (late_done_tx, late_done_rx) = sync_channel(1);
        let late_done_rx = Arc::new(Mutex::new(late_done_rx));
        let mut world = World::new();
        let mut executor = PhaseExecutor::new();

        executor.add_system(Box::new(NamedTaskSystem::new("early-worker", move || {
            late_done_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .expect("late worker did not finish before early worker");
            let _span = acacia_profiler::scope::ScopeGuard::new("span-early");
            acacia_profiler::scope::gauge_static("order-gauge", 1.0);
        })));
        executor.add_system(Box::new(NamedTaskSystem::new("late-worker", move || {
            let _span = acacia_profiler::scope::ScopeGuard::new("span-late");
            acacia_profiler::scope::gauge_static("order-gauge", 2.0);
            late_done_tx.send(()).unwrap();
        })));
        executor.add_schedule_thread_system(Box::new(NamedTaskSystem::new("caller-node", || {
            let _span = acacia_profiler::scope::ScopeGuard::new("span-caller");
        })));

        executor.initialize(&mut world);
        let _ = executor.run_profiled(&mut world);

        let samples = acacia_profiler::scope::take_thread_samples();
        let span_names: Vec<&str> = samples.spans.iter().map(|span| span.name.as_str()).collect();
        assert!(span_names.contains(&"pre-existing"));
        assert!(span_names.contains(&"span-caller"));
        let early_pos = span_names
            .iter()
            .position(|name| *name == "span-early")
            .expect("early worker span recorded");
        let late_pos = span_names
            .iter()
            .position(|name| *name == "span-late")
            .expect("late worker span recorded");
        assert!(early_pos < late_pos);
        assert!(samples.gauges.contains(&acacia_profiler::GaugeRecord {
            name: "order-gauge".to_string(),
            value: 2.0,
        }));
    });
}

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
#[test]
fn multi_segment_runs_reuse_scratch_and_ready_executor_allocations() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    for _ in 0..2 {
        executor.add_system_to_set("seg0", Box::new(LoggingSystem::new("s0-w", log.clone())));
    }
    executor.add_schedule_thread_system_to_set("seg0", Box::new(LoggingSystem::new("s0-c", log.clone())));
    executor.add_exclusive_system_to_set("b0", |_| {});

    for _ in 0..4 {
        executor.add_system_to_set("seg1", Box::new(LoggingSystem::new("s1-w", log.clone())));
    }
    for _ in 0..2 {
        executor.add_schedule_thread_system_to_set("seg1", Box::new(LoggingSystem::new("s1-c", log.clone())));
    }
    executor.add_exclusive_system_to_set("b1", |_| {});
    executor.add_system_to_set("seg2", Box::new(LoggingSystem::new("s2-w", log.clone())));

    executor.configure_set_order("seg0", "b0");
    executor.configure_set_order("b0", "seg1");
    executor.configure_set_order("seg1", "b1");
    executor.configure_set_order("b1", "seg2");
    executor.initialize(&mut world);

    executor.run(&mut world);
    let first_ptrs = executor.parallel_scratch.get_mut().allocation_ptrs();
    executor.run(&mut world);
    let second_ptrs = executor.parallel_scratch.get_mut().allocation_ptrs();
    executor.run(&mut world);
    let third_ptrs = executor.parallel_scratch.get_mut().allocation_ptrs();

    assert_eq!(first_ptrs, second_ptrs);
    assert_eq!(second_ptrs, third_ptrs);
    assert_eq!(log.lock().unwrap().len(), 30);
}

#[test]
fn worker_panic_stops_dependents_barriers_and_subsequent_segments() {
    use crate::command::Command;
    use crate::resource::Resource;

    struct Flushed(bool);
    impl Resource for Flushed {}

    struct SetFlushed;
    impl Command for SetFlushed {
        fn apply(self: Box<Self>, world: &mut World) {
            world.resource_mut::<Flushed>().0 = true;
        }
    }

    let dependent_runs = Arc::new(AtomicUsize::new(0));
    let barrier_runs = Arc::new(AtomicUsize::new(0));
    let after_runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    world.insert_resource(Flushed(false));
    let mut executor = PhaseExecutor::new();

    executor.add_system_to_set(
        "panic",
        Box::new(
            (|mut commands: Commands| {
                commands.add(SetFlushed);
                panic!("worker failed in segment 0");
            })
            .into_system(),
        ),
    );
    executor.add_system_to_set("sibling", Box::new((|| {}).into_system()));
    {
        let dependent_runs = dependent_runs.clone();
        executor.add_system_to_set(
            "dependent",
            Box::new(
                (move || {
                    dependent_runs.fetch_add(1, Ordering::SeqCst);
                })
                .into_system(),
            ),
        );
    }
    {
        let barrier_runs = barrier_runs.clone();
        executor.add_exclusive_system_to_set("barrier", move |_| {
            barrier_runs.fetch_add(1, Ordering::SeqCst);
        });
    }
    {
        let after_runs = after_runs.clone();
        executor.add_system_to_set(
            "after",
            Box::new(
                (move || {
                    after_runs.fetch_add(1, Ordering::SeqCst);
                })
                .into_system(),
            ),
        );
    }

    executor.configure_set_order("panic", "dependent");
    executor.configure_set_order("dependent", "barrier");
    executor.configure_set_order("sibling", "barrier");
    executor.configure_set_order("barrier", "after");
    executor.initialize(&mut world);

    let result = std::panic::catch_unwind(AssertUnwindSafe(|| executor.run(&mut world)));

    assert!(result.is_err());
    assert_eq!(dependent_runs.load(Ordering::SeqCst), 0);
    assert_eq!(barrier_runs.load(Ordering::SeqCst), 0);
    assert_eq!(after_runs.load(Ordering::SeqCst), 0);
    assert!(!world.resource::<Flushed>().0);
}

#[test]
fn caught_worker_panic_resets_ready_executor_for_subsequent_runs() {
    let should_panic = Arc::new(AtomicBool::new(true));
    let barrier_runs = Arc::new(AtomicUsize::new(0));
    let after_runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    {
        let should_panic = should_panic.clone();
        executor.add_system_to_set(
            "seg0",
            Box::new(
                (move || {
                    if should_panic.load(Ordering::Acquire) {
                        panic!("transient worker failure");
                    }
                })
                .into_system(),
            ),
        );
    }
    executor.add_system_to_set("seg0", Box::new((|| {}).into_system()));
    {
        let barrier_runs = barrier_runs.clone();
        executor.add_exclusive_system_to_set("barrier", move |_| {
            barrier_runs.fetch_add(1, Ordering::SeqCst);
        });
    }
    {
        let after_runs = after_runs.clone();
        executor.add_system_to_set(
            "seg1",
            Box::new(
                (move || {
                    after_runs.fetch_add(1, Ordering::SeqCst);
                })
                .into_system(),
            ),
        );
    }

    executor.configure_set_order("seg0", "barrier");
    executor.configure_set_order("barrier", "seg1");
    executor.initialize(&mut world);

    let panicked = std::panic::catch_unwind(AssertUnwindSafe(|| executor.run(&mut world)));
    assert!(panicked.is_err());
    assert_eq!(barrier_runs.load(Ordering::SeqCst), 0);
    assert_eq!(after_runs.load(Ordering::SeqCst), 0);

    should_panic.store(false, Ordering::Release);
    executor.run(&mut world);
    assert_eq!(barrier_runs.load(Ordering::SeqCst), 1);
    assert_eq!(after_runs.load(Ordering::SeqCst), 1);
}
