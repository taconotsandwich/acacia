use core::panic::AssertUnwindSafe;

use super::*;

// Blocks each node until the other has started on a different thread, so it
// only terminates when there really are workers.
#[cfg(feature = "parallel")]
#[test]
fn schedule_thread_node_stays_on_caller_and_overlaps_compatible_worker() {
    let schedule_thread = std::thread::current().id();
    let serial_thread = Arc::new(Mutex::new(None));
    let worker_thread = Arc::new(Mutex::new(None));
    let (started_sender, started_receiver) = sync_channel(1);
    let (release_sender, release_receiver) = sync_channel(1);
    let started_receiver = Arc::new(Mutex::new(started_receiver));
    let release_receiver = Arc::new(Mutex::new(release_receiver));

    let parallel = {
        let worker_thread = worker_thread.clone();
        let release_receiver = release_receiver.clone();
        move || {
            let current = std::thread::current().id();
            *worker_thread.lock().unwrap() = Some(current);
            started_sender.send(current).unwrap();
            release_receiver
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .expect("serial node did not overlap the worker");
        }
    };
    let serial = {
        let serial_thread = serial_thread.clone();
        let started_receiver = started_receiver.clone();
        move || {
            *serial_thread.lock().unwrap() = Some(std::thread::current().id());
            started_receiver
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(2))
                .expect("parallel worker did not start");
            let _ = release_sender.send(());
        }
    };

    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(Box::new(parallel.into_system()));
    executor.add_schedule_thread_system(Box::new(serial.into_system()));
    executor.initialize(&mut world);
    executor.run(&mut world);

    assert_eq!(*serial_thread.lock().unwrap(), Some(schedule_thread));
    assert_ne!(*worker_thread.lock().unwrap(), Some(schedule_thread));
}

#[cfg(feature = "parallel")]
#[test]
fn parallel_frontier_dispatches_every_worker_system() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    for _ in 0..2 {
        let runs = runs.clone();
        executor.add_system(Box::new(
            (move || {
                runs.fetch_add(1, Ordering::SeqCst);
            })
            .into_system(),
        ));
    }
    executor.initialize(&mut world);

    executor.run(&mut world);

    assert_eq!(runs.load(Ordering::SeqCst), 2);
    assert_eq!(executor.parallel_scratch.get_mut().last_worker_run_counts(), (0, 2));
}

#[cfg(feature = "parallel")]
#[test]
fn lone_frontier_runs_on_the_schedule_thread() {
    let schedule_thread = std::thread::current().id();
    let left_thread = Arc::new(Mutex::new(None));
    let right_thread = Arc::new(Mutex::new(None));
    let last_thread = Arc::new(Mutex::new(None));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    {
        let left_thread = left_thread.clone();
        executor.add_system_to_set(
            "left",
            Box::new(
                (move || {
                    *left_thread.lock().unwrap() = Some(std::thread::current().id());
                })
                .into_system(),
            ),
        );
    }
    {
        let right_thread = right_thread.clone();
        executor.add_system_to_set(
            "right",
            Box::new(
                (move || {
                    *right_thread.lock().unwrap() = Some(std::thread::current().id());
                })
                .into_system(),
            ),
        );
    }
    {
        let last_thread = last_thread.clone();
        executor.add_system_to_set(
            "last",
            Box::new(
                (move || {
                    *last_thread.lock().unwrap() = Some(std::thread::current().id());
                })
                .into_system(),
            ),
        );
    }
    executor.configure_set_order("left", "last");
    executor.configure_set_order("right", "last");
    executor.initialize(&mut world);

    executor.run(&mut world);

    let left_id = *left_thread.lock().unwrap();
    let right_id = *right_thread.lock().unwrap();
    assert!(left_id.is_some() && left_id != Some(schedule_thread));
    assert!(right_id.is_some() && right_id != Some(schedule_thread));
    assert_eq!(*last_thread.lock().unwrap(), Some(schedule_thread));
    assert_eq!(executor.parallel_scratch.get_mut().last_worker_run_counts(), (1, 2));
}

// The independent system waits until the dependent one has started. If the
// schedule thread ran the independent system itself, the first system's
// completion would wait behind it, and the dependent could never start.
#[cfg(feature = "parallel")]
#[test]
fn finished_worker_releases_its_dependent_while_another_system_runs() {
    let (started_sender, started_receiver) = sync_channel(1);
    let started_receiver = Arc::new(Mutex::new(started_receiver));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set("first", Box::new((|| {}).into_system()));
    executor.add_system_to_set(
        "dependent",
        Box::new(
            (move || {
                let _ = started_sender.send(());
            })
            .into_system(),
        ),
    );
    executor.add_system_to_set(
        "independent",
        Box::new(
            (move || {
                started_receiver
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(2))
                    .expect("dependent system did not start while another system ran");
            })
            .into_system(),
        ),
    );
    executor.configure_set_order("first", "dependent");
    executor.initialize(&mut world);

    executor.run(&mut world);
}

#[derive(Clone, Copy)]
enum TestRunMode {
    Parallel,
    Sequential,
    Profiled,
}

fn run_mixed_workload(mode: TestRunMode) -> (Vec<String>, u32, Vec<(String, bool)>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    {
        let log = log.clone();
        executor.add_system_to_set(
            "worker-a",
            Box::new(
                (move |mut commands: Commands| {
                    log.lock().unwrap().push("parallel-a".to_string());
                    commands.spawn_empty();
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_schedule_thread_system_to_set(
            "schedule-thread",
            Box::new(
                (move |mut commands: Commands| {
                    log.lock().unwrap().push("serial".to_string());
                    commands.spawn_empty();
                })
                .into_system(),
            ),
        );
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("exclusive-a", move |world| {
            log.lock().unwrap().push(format!("exclusive:{}", world.alive_count()));
        });
    }
    {
        let log = log.clone();
        executor.add_exclusive_system_to_set("exclusive-b", move |world| {
            world.spawn();
            log.lock().unwrap().push(format!("world:{}", world.alive_count()));
        });
    }
    {
        let log = log.clone();
        executor.add_system_to_set(
            "worker-b",
            Box::new(
                (move |mut commands: Commands| {
                    log.lock().unwrap().push("parallel-b".to_string());
                    commands.spawn_empty();
                })
                .into_system(),
            ),
        );
    }

    executor.configure_set_order("worker-a", "schedule-thread");
    executor.configure_set_order("schedule-thread", "worker-b");
    executor.configure_set_order("worker-b", "exclusive-a");
    executor.configure_set_order("exclusive-a", "exclusive-b");

    if matches!(mode, TestRunMode::Sequential) {
        executor.set_parallel(false);
    }
    executor.initialize(&mut world);
    let timings = if matches!(mode, TestRunMode::Profiled) {
        executor.run_profiled(&mut world)
    } else {
        executor.run(&mut world);
        Vec::new()
    };

    let entries = log.lock().unwrap().clone();
    let timing_names = timings
        .into_iter()
        .map(|timing| (timing.name, timing.exclusive))
        .collect();
    (entries, world.alive_count(), timing_names)
}

#[test]
fn parallel_sequential_and_profiled_paths_have_identical_effects() {
    let parallel = run_mixed_workload(TestRunMode::Parallel);
    let sequential = run_mixed_workload(TestRunMode::Sequential);
    let profiled = run_mixed_workload(TestRunMode::Profiled);

    assert_eq!(parallel.0, sequential.0);
    assert_eq!(parallel.0, profiled.0);
    assert_eq!(parallel.1, 4);
    assert_eq!(parallel.1, sequential.1);
    assert_eq!(parallel.1, profiled.1);
    // Native and exclusive nodes alike are timed under their closure's name.
    assert_eq!(profiled.2.len(), 5);
    assert!(
        profiled
            .2
            .iter()
            .all(|(name, _)| name.ends_with("::run_mixed_workload::{{closure}}"))
    );
    assert_eq!(profiled.2.iter().filter(|(_, exclusive)| *exclusive).count(), 2);
}

#[cfg(feature = "std")]
#[test]
fn profiled_frame_names_exclusive_systems_by_their_function() {
    use crate::{Phase, Schedule, enable_profiling, take_frame_timings};
    fn named_exclusive_system(_world: &mut World) {}

    enable_profiling(true);
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_exclusive_system(Phase::Update, named_exclusive_system);
    schedule.run_once(&mut world);
    let names: Vec<String> = take_frame_timings()
        .expect("a profiled frame records its timings")
        .system_timings
        .into_iter()
        .filter(|timing| timing.phase == Phase::Update.as_str())
        .map(|timing| timing.name)
        .collect();
    enable_profiling(false);

    assert_eq!(names.len(), 1);
    assert!(
        names[0].ends_with("::named_exclusive_system"),
        "exclusive system timing is named {:?}",
        names[0]
    );
}

// Each worker system waits until the other has started, so a profiled run
// only finishes when profiling keeps the systems on parallel workers.
#[cfg(feature = "parallel")]
#[test]
fn profiled_run_keeps_worker_systems_parallel() {
    let (left_started, left_seen) = sync_channel(1);
    let (right_started, right_seen) = sync_channel(1);
    let left_seen = Arc::new(Mutex::new(left_seen));
    let right_seen = Arc::new(Mutex::new(right_seen));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    for (started, other) in [(left_started, right_seen), (right_started, left_seen)] {
        executor.add_system(Box::new(
            (move || {
                let _ = started.send(());
                other
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(2))
                    .expect("profiled worker systems did not overlap");
            })
            .into_system(),
        ));
    }
    executor.initialize(&mut world);

    let timings = executor.run_profiled(&mut world);

    assert_eq!(timings.len(), 2);
    assert!(timings.iter().all(|timing| timing.thread != 0));
}

// Spans, counters, and gauges that worker systems record reach the schedule
// thread, where the frame's profiler drains them.
#[cfg(all(feature = "parallel", feature = "profiler"))]
#[test]
fn profiled_worker_spans_reach_the_schedule_thread() {
    with_profiler_scope_enabled(|| {
        let mut world = World::new();
        let mut executor = PhaseExecutor::new();
        for _ in 0..2 {
            executor.add_system(Box::new(
                (|| {
                    let _span = acacia_profiler::scope::ScopeGuard::new("worker-span");
                    acacia_profiler::scope::counter_static("worker-counter", 3);
                    acacia_profiler::scope::gauge_static("worker-gauge", 9.0);
                })
                .into_system(),
            ));
        }
        executor.initialize(&mut world);
        drop(acacia_profiler::scope::take_thread_samples());
        acacia_profiler::scope::set_frame_origin(std::time::Instant::now());

        let timings = executor.run_profiled(&mut world);
        let samples = acacia_profiler::scope::take_thread_samples();

        assert!(timings.iter().all(|timing| timing.thread != 0));
        assert_eq!(
            samples.spans.iter().filter(|span| span.name == "worker-span").count(),
            2
        );
        assert!(samples.counters.contains(&acacia_profiler::CounterRecord {
            name: "worker-counter".to_string(),
            value: 6,
        }));
        assert!(samples.gauges.contains(&acacia_profiler::GaugeRecord {
            name: "worker-gauge".to_string(),
            value: 9.0,
        }));
    });
}

#[cfg(feature = "std")]
#[test]
fn schedule_respects_profiling_detail_levels_and_records_start_us() {
    use crate::{Phase, ProfilingDetailLevel, Schedule, enable_profiling, set_profiling_detail, take_frame_timings};

    enable_profiling(true);
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, || {
        std::thread::sleep(core::time::Duration::from_micros(50));
    });
    schedule.add_system(Phase::Update, || {
        std::thread::sleep(core::time::Duration::from_micros(50));
    });

    set_profiling_detail(ProfilingDetailLevel::Minimal);
    schedule.run_once(&mut world);
    let minimal = take_frame_timings().expect("minimal frame records phase timings");
    assert!(minimal.phase_us[0] > 0.0);
    assert!(minimal.system_timings.is_empty());

    set_profiling_detail(ProfilingDetailLevel::Standard);
    schedule.run_once(&mut world);
    let standard = take_frame_timings().expect("standard frame records system timings");
    assert_eq!(standard.system_timings.len(), 2);
    assert!(standard.system_timings[1].start_us >= standard.system_timings[0].start_us);

    set_profiling_detail(ProfilingDetailLevel::Detailed);
    enable_profiling(false);
}

// Exercises the nested-pool branch inside the threaded `run`, which only
// exists when `parallel` is on.
#[cfg(feature = "parallel")]
#[test]
fn nested_single_worker_pool_uses_deadlock_free_sequential_path() {
    let runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    {
        let runs = runs.clone();
        executor.add_system(Box::new(
            (move || {
                runs.fetch_add(1, Ordering::SeqCst);
            })
            .into_system(),
        ));
    }
    executor.add_schedule_thread_system(Box::new((|| {}).into_system()));
    executor.initialize(&mut world);

    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(|| executor.run(&mut world));

    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[cfg(feature = "parallel")]
#[test]
fn single_node_parallel_phase_flushes_deferred_commands() {
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(Box::new(
        (|mut commands: Commands| {
            commands.spawn_empty();
        })
        .into_system(),
    ));
    executor.initialize(&mut world);

    executor.run(&mut world);

    assert_eq!(world.alive_count(), 1);
}

#[cfg(feature = "parallel")]
#[test]
fn serialized_worker_nodes_stay_on_the_schedule_thread() {
    let schedule_thread = std::thread::current().id();
    let threads = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();

    for index in 0..4 {
        let threads = threads.clone();
        let set = format!("serial-{index}");
        executor.add_system_to_set(
            &set,
            Box::new(
                (move || {
                    threads.lock().unwrap().push(std::thread::current().id());
                })
                .into_system(),
            ),
        );
        if index > 0 {
            executor.configure_set_order(&format!("serial-{}", index - 1), &set);
        }
    }
    executor.initialize(&mut world);

    executor.run(&mut world);

    let threads = threads.lock().unwrap();
    assert_eq!(threads.len(), 4);
    assert!(threads.iter().all(|thread| *thread == schedule_thread));
}

#[test]
fn worker_panic_does_not_release_dependent_nodes() {
    let dependent_runs = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system_to_set("panic", Box::new((|| panic!("worker failed")).into_system()));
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
    executor.configure_set_order("panic", "dependent");
    executor.initialize(&mut world);

    let result = std::panic::catch_unwind(AssertUnwindSafe(|| executor.run(&mut world)));

    assert!(result.is_err());
    assert_eq!(dependent_runs.load(Ordering::SeqCst), 0);
}

#[cfg(feature = "std")]
#[test]
fn profiled_run_records_start_offset_after_frame_origin() {
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(Box::new((|| {}).into_system()));
    executor.add_exclusive_system(|_: &mut World| {});
    executor.initialize(&mut world);

    let origin = Instant::now();
    std::thread::sleep(core::time::Duration::from_millis(2));
    let timings = executor.run_profiled_from(&mut world, Some(origin), false);

    assert_eq!(timings.len(), 2);
    for timing in &timings {
        assert!(
            timing.start_us > 0.0,
            "system `{}` timing after frame origin must have positive start_us, got {}",
            timing.name,
            timing.start_us
        );
    }
}
