//! Counted cases are measured side by side, ahead of the loop that judges
//! them: the instructions a program executes do not depend on what else the
//! host runs, and one at a time they leave all but one of its cores idle.

use super::{Batch, BenchmarkSelection, BenchmarkTarget, Program, execute, needs_quiet};
use acacia_dev_support::host_telemetry::host_memory;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    thread,
};

/// One measurement of one case, whose raw output goes to `folder`.
pub(super) struct Measurement<'a> {
    pub target: &'a BenchmarkTarget,
    pub program: &'a Program,
    pub case: &'a str,
    pub folder: PathBuf,
}

/// The free memory a counted case needs before it is run beside others.
const CASE_MEMORY_KIB: u64 = 2 * 1024 * 1024;

/// How many cases this host holds at once: one per core, in free memory. One
/// where the host does not say how much is free.
pub(super) fn width() -> usize {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    host_memory().map_or(1, |memory| {
        fitting(cores, memory.total_kib.saturating_sub(memory.used_kib))
    })
}

fn fitting(cores: usize, free_kib: u64) -> usize {
    usize::try_from(free_kib / CASE_MEMORY_KIB).map_or(cores, |cases| cases.clamp(1, cores))
}

/// Whether the cases of `target` can run beside others: it only counts
/// instructions, and needs no device a probe looks for, which they would share.
pub(super) fn side_by_side(selection: &BenchmarkSelection, target: &BenchmarkTarget) -> bool {
    let cases: Vec<_> = target.cases.iter().map(String::as_str).collect();
    target.instructions()
        && !target.grouped()
        && !needs_quiet(target, &cases)
        && target
            .capabilities
            .iter()
            .all(|name| selection.capabilities[name].probe.is_none())
}

/// Takes every measurement, `width` at a time, and returns what each gave by
/// its folder.
pub(super) fn collect(measurements: Vec<Measurement<'_>>, width: usize) -> BTreeMap<PathBuf, Result<Batch, String>> {
    let total = measurements.len();
    let waiting = Mutex::new(measurements.into_iter());
    let next = || waiting.lock().unwrap_or_else(PoisonError::into_inner).next();
    let finished = Mutex::new(BTreeMap::new());
    thread::scope(|scope| {
        for _ in 0..width.min(total) {
            scope.spawn(|| {
                while let Some(measurement) = next() {
                    let Measurement {
                        target,
                        program,
                        case,
                        folder,
                    } = measurement;
                    let result = execute::collect(target, program, Some(case), &folder);
                    let mut finished = finished.lock().unwrap_or_else(PoisonError::into_inner);
                    finished.insert(folder, result);
                    println!("COUNTED {} of {total}: {case}", finished.len());
                }
            });
        }
    });
    finished.into_inner().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "../../tests/bench/runner/counted.rs"]
mod tests;
