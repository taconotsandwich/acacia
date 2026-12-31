use std::thread::ThreadId;

use super::super::parallel::SYSTEM_HAND_OFF;
use super::*;

type Threads = Arc<Mutex<Vec<ThreadId>>>;

/// What the pool costs a segment of two systems.
const PAIR_HAND_OFF: Duration = SYSTEM_HAND_OFF.saturating_mul(2);

fn noting_system(threads: &Threads, busy: Duration) -> Box<dyn System> {
    let threads = threads.clone();
    Box::new(
        (move || {
            threads.lock().unwrap().push(std::thread::current().id());
            std::thread::sleep(busy);
        })
        .into_system(),
    )
}

/// Two systems with nothing in common, so both are ready at once. Each notes
/// the thread it runs on, then sleeps for `busy`.
fn independent_pair(busy: Duration) -> (PhaseExecutor, World, Threads) {
    let threads = Threads::default();
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    for _ in 0..2 {
        executor.add_system(noting_system(&threads, busy));
    }
    executor.initialize(&mut world);
    (executor, world, threads)
}

fn on_schedule_thread(threads: &Threads) -> Vec<bool> {
    let schedule_thread = std::thread::current().id();
    threads
        .lock()
        .unwrap()
        .drain(..)
        .map(|thread| thread == schedule_thread)
        .collect()
}

#[test]
fn unmeasured_segment_goes_to_the_pool_which_measures_its_systems() {
    let (mut executor, mut world, threads) = independent_pair(PAIR_HAND_OFF);

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [false, false]);
    let scratch = executor.parallel_scratch.get_mut();
    assert_eq!(scratch.last_worker_run_counts(), (0, 2));
    let work = scratch.last_work(0).expect("a pooled run measures its segment");
    assert!(work >= PAIR_HAND_OFF * 2, "two systems slept for {work:?} together");
}

#[test]
fn segment_shorter_than_the_hand_off_runs_on_the_schedule_thread() {
    let (mut executor, mut world, threads) = independent_pair(Duration::ZERO);
    *executor.parallel_scratch.get_mut().last_work(0) = Some(PAIR_HAND_OFF - Duration::from_nanos(1));

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [true, true]);
    let scratch = executor.parallel_scratch.get_mut();
    assert_eq!(scratch.last_worker_run_counts(), (2, 0));
    assert!(scratch.last_work(0).is_some(), "the run measures the segment again");
}

#[test]
fn segment_as_long_as_the_hand_off_goes_to_the_pool() {
    let (mut executor, mut world, threads) = independent_pair(Duration::ZERO);
    *executor.parallel_scratch.get_mut().last_work(0) = Some(PAIR_HAND_OFF);

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [false, false]);
    assert_eq!(executor.parallel_scratch.get_mut().last_worker_run_counts(), (0, 2));
}

#[test]
fn segment_that_grows_on_the_schedule_thread_returns_to_the_pool() {
    let (mut executor, mut world, threads) = independent_pair(PAIR_HAND_OFF);
    *executor.parallel_scratch.get_mut().last_work(0) = Some(Duration::ZERO);

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [true, true]);
    let work = executor
        .parallel_scratch
        .get_mut()
        .last_work(0)
        .expect("a segment that could overlap is measured");
    assert!(work >= PAIR_HAND_OFF * 2, "two systems slept for {work:?} together");

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [false, false]);
}

#[test]
fn short_segment_keeps_a_schedule_thread_system_beside_a_worker_system() {
    let threads = Threads::default();
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    executor.add_system(noting_system(&threads, Duration::ZERO));
    executor.add_schedule_thread_system(noting_system(&threads, Duration::ZERO));
    executor.initialize(&mut world);
    *executor.parallel_scratch.get_mut().last_work(0) = Some(Duration::ZERO);

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [true, true]);
    assert_eq!(executor.parallel_scratch.get_mut().last_worker_run_counts(), (1, 0));
}

#[test]
fn segment_of_schedule_thread_systems_is_never_timed() {
    let threads = Threads::default();
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    for _ in 0..2 {
        executor.add_schedule_thread_system(noting_system(&threads, Duration::ZERO));
    }
    executor.initialize(&mut world);

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [true, true]);
    assert_eq!(*executor.parallel_scratch.get_mut().last_work(0), None);
}

#[test]
fn rebuilt_plan_forgets_what_its_segments_measured() {
    let (mut executor, mut world, threads) = independent_pair(Duration::ZERO);
    *executor.parallel_scratch.get_mut().last_work(0) = Some(Duration::ZERO);

    executor.add_system(noting_system(&threads, Duration::ZERO));
    executor.initialize(&mut world);

    assert_eq!(*executor.parallel_scratch.get_mut().last_work(0), None);
    executor.run(&mut world);
    assert_eq!(on_schedule_thread(&threads), [false, false, false]);
}

#[test]
fn independent_schedule_thread_systems_run_newest_first() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    for name in ["first", "second", "third"] {
        executor.add_schedule_thread_system(Box::new(LoggingSystem::new(name, log.clone())));
    }
    executor.initialize(&mut world);

    executor.run(&mut world);
    executor.run(&mut world);

    assert_eq!(
        *log.lock().unwrap(),
        ["third", "second", "first", "third", "second", "first"]
    );
}

#[test]
fn hand_off_grows_with_the_systems_of_the_segment() {
    let threads = Threads::default();
    let mut world = World::new();
    let mut executor = PhaseExecutor::new();
    for _ in 0..3 {
        executor.add_system(noting_system(&threads, Duration::ZERO));
    }
    executor.initialize(&mut world);
    *executor.parallel_scratch.get_mut().last_work(0) = Some(SYSTEM_HAND_OFF * 3 - Duration::from_nanos(1));

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [true, true, true]);

    *executor.parallel_scratch.get_mut().last_work(0) = Some(SYSTEM_HAND_OFF * 3);

    executor.run(&mut world);

    assert_eq!(on_schedule_thread(&threads), [false, false, false]);
}
