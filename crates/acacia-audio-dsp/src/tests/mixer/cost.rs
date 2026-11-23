use super::*;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn cost(avg_micros: u64, max_micros: u64, window: u64, measurements: u64) -> CpuCost {
    CpuCost {
        avg_micros,
        max_micros,
        window,
        measurements,
    }
}

#[test]
fn the_first_run_seeds_the_average_and_later_ones_move_it_a_sixteenth() {
    let meter = CostMeter::default();
    assert_eq!(meter.read(), CpuCost::default());
    meter.record(0, Duration::from_micros(100));
    assert_eq!(meter.read(), cost(100, 100, 0, 1));
    meter.record(0, Duration::from_micros(200));
    assert_eq!(meter.read(), cost(106, 200, 0, 2));
    meter.record(0, Duration::from_micros(10));
    assert_eq!(meter.read(), cost(100, 200, 0, 3));
    assert_eq!(meter.reset(), 1);
    assert_eq!(meter.read(), cost(0, 0, 1, 0));
    meter.record(1, Duration::from_micros(40));
    assert_eq!(meter.read(), cost(40, 40, 1, 1));
}

#[test]
fn a_steady_cost_is_reached_to_the_microsecond() {
    let meter = CostMeter::default();
    meter.record(0, Duration::from_micros(100));
    for _ in 0..200 {
        meter.record(0, Duration::from_micros(110));
    }
    assert_eq!(meter.read(), cost(110, 110, 0, 201));
}

#[test]
fn zero_cost_measurements_are_counted_and_the_first_measurable_run_seeds_the_average() {
    let meter = CostMeter::default();
    meter.record(0, Duration::ZERO);
    meter.record(0, Duration::ZERO);
    assert_eq!(meter.read(), cost(0, 0, 0, 2));
    meter.record(0, Duration::from_micros(50));
    assert_eq!(meter.read(), cost(50, 50, 0, 3));
}

#[test]
fn reset_discards_in_flight_work_and_repeated_resets_do_not_reuse_old_samples() {
    let meter = CostMeter::default();
    let old = meter.window();
    meter.record(old, Duration::from_micros(100));
    let skipped = meter.reset();
    let current = meter.reset();
    meter.record(old, Duration::from_secs(10));
    meter.record(skipped, Duration::from_secs(20));
    assert_eq!(meter.read(), cost(0, 0, current, 0));
    meter.record(current, Duration::from_micros(40));
    assert_eq!(meter.read(), cost(40, 40, current, 1));
}

#[test]
fn concurrent_resets_never_publish_a_measurement_from_an_old_window() {
    use std::sync::{Arc, Barrier};
    let meter = Arc::new(CostMeter::default());
    let barrier = Arc::new(Barrier::new(2));
    let writer = {
        let meter = Arc::clone(&meter);
        let barrier = Arc::clone(&barrier);
        std::thread::spawn(move || {
            for _ in 0..2000 {
                let window = meter.window();
                barrier.wait();
                barrier.wait();
                meter.record(window, Duration::from_micros(window + 1));
                let window = meter.window();
                meter.record(window, Duration::from_micros(window + 1));
                barrier.wait();
            }
        })
    };
    for expected in 1..=2000 {
        barrier.wait();
        assert_eq!(meter.reset(), expected);
        barrier.wait();
        for _ in 0..10 {
            let value = meter.read();
            assert_eq!(value.window, expected);
            assert!(value.measurements <= 1);
            if value.measurements > 0 {
                assert_eq!(value, cost(expected + 1, expected + 1, expected, 1));
            }
        }
        barrier.wait();
        assert_eq!(meter.read().measurements, 1);
    }
    writer.join().unwrap();
}

#[test]
fn grouped_measurements_share_publication_and_reset() {
    let group = CostGroup::<2>::default();
    group.record_all(
        0,
        [
            Some(Duration::from_micros(40)),
            Some(Duration::from_micros(10)),
        ],
    );
    assert_eq!(group.read_all(), [cost(40, 40, 0, 1), cost(10, 10, 0, 1)]);
    group.record_all(0, [Some(Duration::from_micros(40)), None]);
    assert_eq!(group.read_all(), [cost(40, 40, 0, 2), cost(10, 10, 0, 1)]);
    group.reset();
    group.record_all(0, [Some(Duration::from_secs(10)); 2]);
    assert_eq!(group.read_all(), [cost(0, 0, 1, 0); 2]);
    group.record_all(1, [Some(Duration::from_micros(20)), None]);
    assert_eq!(group.read_all(), [cost(20, 20, 1, 1), cost(0, 0, 1, 0)]);
}

#[test]
fn reading_during_group_publication_never_mixes_measurements() {
    use std::sync::{Arc, Barrier};
    let group = Arc::new(CostGroup::<3>::default());
    let barrier = Arc::new(Barrier::new(2));
    let writer = {
        let group = Arc::clone(&group);
        let barrier = Arc::clone(&barrier);
        std::thread::spawn(move || {
            barrier.wait();
            for _ in 0..50_000 {
                let window = group.window();
                group.record_all(window, [Some(Duration::from_micros(window + 1)); 3]);
            }
        })
    };
    barrier.wait();
    for index in 0..50_000 {
        if index % 16 == 0 {
            group.reset();
        }
        let [first, second, third] = group.read_all();
        assert_eq!(first, second);
        assert_eq!(first, third);
        if first.measurements > 0 {
            assert_eq!(first.avg_micros, first.window + 1);
            assert_eq!(first.max_micros, first.window + 1);
        }
    }
    writer.join().unwrap();
}

#[test]
fn timing_metering_and_reset_never_allocate_or_free() {
    let meter = CostMeter::default();
    let group = CostGroup::<3>::default();
    let operations = testing::with_clock(|| {
        measure_memory_operations(|| {
            let window = meter.window();
            let stopwatch = Stopwatch::start();
            testing::advance(Duration::from_millis(2));
            meter.record(window, stopwatch.elapsed());
            let _ = meter.read();
            meter.reset();
            group.record_all(group.window(), [Some(Duration::ZERO); 3]);
            let _ = group.read_all();
            group.reset();
        })
    });
    assert_eq!(operations, MemoryOperations::default());
}

#[test]
fn controlled_stopwatches_share_explicit_nested_time_and_stay_thread_local() {
    testing::with_clock(|| {
        let outer = Stopwatch::start();
        testing::advance(Duration::from_millis(2));
        let inner = Stopwatch::start();
        testing::advance(Duration::from_millis(3));
        assert_eq!(inner.elapsed(), Duration::from_millis(3));
        assert_eq!(outer.elapsed(), Duration::from_millis(5));
        assert_eq!(std::thread::spawn(testing::now).join().unwrap(), None);
    });
    assert_eq!(testing::now(), None);
}

#[test]
fn controlled_clock_is_reset_after_a_panicking_workload() {
    let failed = std::panic::catch_unwind(|| {
        testing::with_clock(|| {
            testing::advance(Duration::from_millis(7));
            panic!("stop the controlled workload");
        })
    });
    assert!(failed.is_err());
    assert_eq!(testing::now(), None);
    testing::with_clock(|| assert_eq!(Stopwatch::start().elapsed(), Duration::ZERO));
}
