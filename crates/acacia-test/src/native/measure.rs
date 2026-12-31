use std::time::Instant;

use super::{TestContext, TestStep};
use crate::{
    MeasureBudget, MeasureOptions, Measurement, SourceLocation, TestFailure,
    allocator::{Heap, ProcessCountingAllocator},
    measure::{read_peak_rss_bytes, summarize_measurement},
};

pub struct Measure;

impl Measure {
    /// Starts a host-measured frame window on `test` and returns the
    /// [`TestStep`] that advances past the warm-up and sample frames.
    #[track_caller]
    pub fn frames(
        test: &mut TestContext,
        name: impl Into<String>,
        options: MeasureOptions,
        budget: Option<MeasureBudget>,
    ) -> Result<TestStep, TestFailure> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(TestFailure::assertion("measurement name must be nonempty"));
        }
        options
            .validate()
            .map_err(|error| TestFailure::assertion(error.to_string()))?;
        if let Some(budget) = budget {
            budget
                .validate()
                .map_err(|error| TestFailure::assertion(error.to_string()))?;
        }
        let total_frames = u64::from(options.warmup_frames) + u64::from(options.sample_frames);
        let caller = std::panic::Location::caller();
        test.push_begin_measure(
            name,
            options,
            budget,
            SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            },
        );
        Ok(TestStep::WaitFrames(total_frames))
    }

    /// Measures `iterations` executions of `body` synchronously (for unit and
    /// `ScriptHarness` tests), reading peak RSS high-water mark before and
    /// after the loop to report window growth. Native allocations are measured
    /// only when [`ProcessCountingAllocator`] is installed.
    #[track_caller]
    pub fn run(name: impl Into<String>, iterations: u32, body: impl FnMut()) -> Result<Measurement, TestFailure> {
        run_with(
            name.into(),
            iterations,
            body,
            ProcessCountingAllocator::is_installed(),
            || {
                let start = Instant::now();
                move || start.elapsed().as_secs_f64() * 1_000.0
            },
            Heap::now,
            read_peak_rss_bytes,
        )
    }
}

pub(crate) fn run_with<Timer: FnOnce() -> f64>(
    name: String,
    iterations: u32,
    mut body: impl FnMut(),
    allocations_measured: bool,
    mut start_timer: impl FnMut() -> Timer,
    mut read_allocations: impl FnMut() -> Heap,
    mut read_peak_rss: impl FnMut() -> Option<u64>,
) -> Result<Measurement, TestFailure> {
    if name.trim().is_empty() {
        return Err(TestFailure::assertion("measurement name must be nonempty"));
    }
    if iterations == 0 {
        return Err(TestFailure::assertion(
            "measurement iterations must be greater than zero",
        ));
    }
    let start_peak_rss = read_peak_rss();
    let mut frame_times_ms = Vec::with_capacity(iterations as usize);
    let mut total_allocations = 0u64;
    let mut total_allocated_bytes = 0u64;
    for _ in 0..iterations {
        let before = if allocations_measured {
            read_allocations()
        } else {
            Heap::default()
        };
        let stop = start_timer();
        body();
        let elapsed_ms = stop();
        let after = if allocations_measured {
            read_allocations()
        } else {
            Heap::default()
        };
        frame_times_ms.push(if elapsed_ms.is_finite() && elapsed_ms >= 0.0 {
            elapsed_ms
        } else {
            0.0
        });
        if allocations_measured {
            total_allocations = total_allocations.saturating_add(after.allocations.saturating_sub(before.allocations));
            total_allocated_bytes =
                total_allocated_bytes.saturating_add(after.allocated_bytes.saturating_sub(before.allocated_bytes));
        }
    }
    let end_peak_rss = read_peak_rss();
    let peak_rss_growth_bytes = start_peak_rss
        .zip(end_peak_rss)
        .map(|(start, end)| end.saturating_sub(start));
    Ok(summarize_measurement(
        name,
        frame_times_ms,
        allocations_measured.then_some((total_allocations, total_allocated_bytes)),
        peak_rss_growth_bytes,
        None,
    ))
}

#[cfg(test)]
#[path = "../tests/native/measure.rs"]
mod tests;
