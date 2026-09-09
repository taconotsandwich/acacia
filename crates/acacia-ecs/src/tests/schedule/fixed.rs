use super::*;
#[cfg(feature = "std")]
use alloc::sync::Arc;
#[cfg(feature = "std")]
use std::sync::Mutex;

// -- FixedUpdate multi-iteration tests -----------------------------------

#[test]
fn fixed_update_runs_zero_times_when_delta_too_small() {
    fn fixed_sys(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.01; // less than one fixed step
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, fixed_sys);
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 0);
    assert_eq!(world.resource::<FixedTimestep>().tick_count, 0);
}

#[test]
fn fixed_update_runs_once_when_delta_equals_fixed() {
    fn fixed_sys(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.02;
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, fixed_sys);
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 1);
}

#[test]
fn fixed_update_runs_multiple_times() {
    fn fixed_sys(fixed: Res<FixedTimestep>, mut counter: ResMut<Counter>) {
        counter.value += 1;
        assert_eq!(fixed.tick_count, counter.value as u64);
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.05; // enough for 2 iterations (0.04), remainder 0.01
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, fixed_sys);
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 2);
    assert_eq!(world.resource::<FixedTimestep>().tick_count, 2);
    // Accumulator should have ~0.01 leftover
    let acc = world.resource::<FixedTimestep>().accumulator;
    assert!((acc - 0.01).abs() < 1e-6);
}

#[test]
fn fixed_update_accumulates_across_frames() {
    fn fixed_sys(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.015; // not enough for one step
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, fixed_sys);

    // Frame 1: accumulator = 0.015, no iteration
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 0);

    // Frame 2: accumulator = 0.015 + 0.015 = 0.03, one iteration
    world.resource_mut::<FixedTimestep>().delta_secs = 0.015;
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 1);
    let acc = world.resource::<FixedTimestep>().accumulator;
    assert!((acc - 0.01).abs() < 1e-6);
    world.resource_mut::<FixedTimestep>().delta_secs = 0.045;
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<FixedTimestep>().tick_count, 3);
}

#[test]
fn fixed_update_capped_at_max_iterations() {
    fn fixed_sys(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.max_iterations = 4;
    fs.delta_secs = 1.0; // enough for 50 iterations, but capped at 4
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, fixed_sys);
    schedule.run_once(&mut world);

    assert_eq!(world.resource::<Counter>().value, 4);
    assert_eq!(world.resource::<FixedTimestep>().tick_count, 4);
    // Accumulator should be clamped to at most fixed_dt
    let acc = world.resource::<FixedTimestep>().accumulator;
    assert!(acc <= 0.02 + 1e-6);
}

#[test]
fn fixed_update_in_fixed_update_flag() {
    fn check_flag(fs: Res<FixedTimestep>, mut log: ResMut<Log>) {
        log.entries.push(format!("in_fixed={}", fs.in_fixed_update));
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.02;
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, check_flag);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["in_fixed=true"]);
    // After run_once completes, flag should be cleared
    assert!(!world.resource::<FixedTimestep>().in_fixed_update);
}

#[test]
fn fixed_update_without_resource_runs_once() {
    fn fixed_sys(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut world = World::new();
    world.insert_resource(Counter { value: 0 });
    // No FixedTimestep resource inserted

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, fixed_sys);
    schedule.run_once(&mut world);

    // Legacy behavior: runs exactly once
    assert_eq!(world.resource::<Counter>().value, 1);
}

#[test]
fn fixed_update_commands_flush_between_iterations() {
    fn spawn_entity(mut cmds: Commands) {
        cmds.spawn_empty();
    }

    let mut world = World::new();
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.06; // 3 iterations
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::FixedUpdate, spawn_entity);
    schedule.run_once(&mut world);

    // Each iteration spawns 1 entity, commands flush between iterations
    assert_eq!(world.alive_count(), 3);
}

#[test]
#[cfg(feature = "std")]
fn fixed_update_mixed_nodes_match_profiled_execution() {
    fn run(profiled: bool) -> (Vec<(u32, u32)>, u32, usize) {
        fn spawn(mut commands: Commands) {
            commands.spawn_empty();
        }
        fn increment(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        enable_profiling(profiled);
        let observations = Arc::new(Mutex::new(Vec::new()));
        let mut world = World::new();
        world.insert_resource(Counter { value: 0 });
        let mut fixed = FixedTimestep::new();
        fixed.fixed_delta_secs = 0.02;
        fixed.delta_secs = 0.05;
        world.insert_resource(fixed);

        let mut schedule = Schedule::new();
        schedule.add_system(Phase::FixedUpdate, spawn);
        schedule.add_schedule_thread_system(Phase::FixedUpdate, increment);
        schedule.add_exclusive_system(Phase::FixedUpdate, |_| {});
        {
            let observations = observations.clone();
            schedule.add_exclusive_system(Phase::FixedUpdate, move |world| {
                observations
                    .lock()
                    .unwrap()
                    .push((world.alive_count(), world.resource::<Counter>().value));
            });
        }
        schedule.run_once(&mut world);

        let timing_count = take_frame_timings()
            .map(|frame| {
                frame
                    .system_timings
                    .into_iter()
                    .filter(|timing| timing.phase == Phase::FixedUpdate.as_str())
                    .count()
            })
            .unwrap_or(0);
        enable_profiling(false);
        let observed = observations.lock().unwrap().clone();
        (observed, world.alive_count(), timing_count)
    }

    let ordinary = run(false);
    let profiled = run(true);

    assert_eq!(ordinary.0, vec![(1, 1), (2, 2)]);
    assert_eq!(ordinary.0, profiled.0);
    assert_eq!(ordinary.1, profiled.1);
    assert_eq!(profiled.2, 8);
}

#[test]
fn fixed_update_interleaved_with_other_phases() {
    fn early_sys(mut log: ResMut<Log>) {
        log.entries.push("early".to_string());
    }
    fn fixed_sys(mut log: ResMut<Log>) {
        log.entries.push("fixed".to_string());
    }
    fn update_sys(mut log: ResMut<Log>) {
        log.entries.push("update".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 0.02;
    fs.delta_secs = 0.05; // 2 iterations
    world.insert_resource(fs);

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, early_sys);
    schedule.add_system(Phase::FixedUpdate, fixed_sys);
    schedule.add_system(Phase::Update, update_sys);
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    assert_eq!(log.entries, vec!["early", "fixed", "fixed", "update"]);
}

// -- Delayed destroy integration tests -----------------------------------

#[test]
fn delayed_destroy_ticked_during_update_phase() {
    use crate::command::{CommandQueue, Commands};
    use crate::world_access::WorldAccess;

    let mut world = World::new();
    let e = world.spawn();

    // Queue a 0.05 s delayed destroy.
    let mut queue = CommandQueue::new();
    {
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
        cmds.despawn_delayed(e, 0.05);
    }
    queue.apply(&mut world);
    assert!(world.is_alive(e));

    // Set up a FixedTimestep so delta_secs is readable by the scheduler.
    let mut fs = FixedTimestep::new();
    fs.fixed_delta_secs = 1.0; // large so FixedUpdate never fires
    fs.delta_secs = 0.03;
    world.insert_resource(fs);

    let mut schedule = Schedule::new();

    // Frame 1: delta 0.03 -- timer at 0.02, entity still alive.
    schedule.run_once(&mut world);
    assert!(world.is_alive(e));

    // Frame 2: delta 0.03 -- timer at -0.01, entity despawned.
    world.resource_mut::<FixedTimestep>().delta_secs = 0.03;
    schedule.run_once(&mut world);
    assert!(!world.is_alive(e));
}
