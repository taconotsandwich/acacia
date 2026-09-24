use super::*;
use crate::test_allocation::{MemoryOperations, measure_memory_operations};

fn cost(avg_micros: u64, max_micros: u64) -> CpuCost {
    CpuCost {
        avg_micros,
        max_micros,
    }
}

#[test]
fn the_first_run_seeds_the_average_and_later_ones_move_it_a_sixteenth() {
    let meter = CostMeter::default();
    assert_eq!(meter.read(), CpuCost::default());
    meter.record(Duration::from_micros(100));
    assert_eq!(meter.read(), cost(100, 100));
    meter.record(Duration::from_micros(200));
    assert_eq!(meter.read(), cost(106, 200));
    meter.record(Duration::from_micros(10));
    assert_eq!(meter.read(), cost(100, 200), "the peak holds");
    meter.reset();
    assert_eq!(meter.read(), CpuCost::default());
    meter.record(Duration::from_micros(40));
    assert_eq!(meter.read(), cost(40, 40), "a reset meter seeds again");
}

#[test]
fn a_steady_cost_is_reached_to_the_microsecond() {
    // An average kept in whole microseconds would stall ten short of it,
    // since each step would move it by less than one.
    let meter = CostMeter::default();
    meter.record(Duration::from_micros(100));
    for _ in 0..200 {
        meter.record(Duration::from_micros(110));
    }
    assert_eq!(meter.read(), cost(110, 110));
}

#[test]
fn a_meter_that_has_only_seen_instant_runs_seeds_on_the_first_measurable_one() {
    let meter = CostMeter::default();
    meter.record(Duration::ZERO);
    meter.record(Duration::ZERO);
    assert_eq!(meter.read(), CpuCost::default());
    meter.record(Duration::from_micros(50));
    assert_eq!(meter.read(), cost(50, 50));
}

#[test]
fn a_stopwatch_measures_the_time_it_ran() {
    let stopwatch = Stopwatch::start();
    std::thread::sleep(Duration::from_millis(2));
    assert!(stopwatch.elapsed() >= Duration::from_millis(2));
}

#[test]
fn timing_and_metering_never_allocate_or_free() {
    let meter = CostMeter::default();
    let operations = measure_memory_operations(|| {
        let stopwatch = Stopwatch::start();
        meter.record(stopwatch.elapsed());
        let _ = meter.read();
        meter.reset();
    });
    assert_eq!(
        operations,
        MemoryOperations {
            allocations: 0,
            deallocations: 0
        }
    );
}
