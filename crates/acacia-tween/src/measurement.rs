//! Opt-in investigation counters. Timings are inclusive and instrumented;
//! end-to-end latency budgets must use a build without this feature.
use std::{cell::Cell, time::Instant};

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub enum Stage {
    Preparation,
    Bindings,
    Instantiation,
    Preflight,
    Ordering,
    Boundaries,
    Claims,
    Evaluation,
    Writes,
    Delivery,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StageMetrics {
    pub calls: u64,
    pub nanos: u64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Metrics {
    pub stages: [StageMetrics; 10],
    pub candidates: u64,
    pub overlap_checks: u64,
    pub conflicts: u64,
    pub boundaries: u64,
    pub writes: u64,
    pub visited_roots: u64,
}
thread_local! { static METRICS: Cell<Metrics> = const { Cell::new(Metrics {
    stages: [StageMetrics { calls: 0, nanos: 0 }; 10], candidates: 0,
    overlap_checks: 0, conflicts: 0, boundaries: 0, writes: 0, visited_roots: 0,
}) }; }
pub fn take() -> Metrics {
    METRICS.with(|value| value.replace(Metrics::default()))
}
pub(crate) fn count(update: impl FnOnce(&mut Metrics)) {
    METRICS.with(|value| {
        let mut metrics = value.get();
        update(&mut metrics);
        value.set(metrics);
    });
}
pub(crate) struct Scope {
    stage: Stage,
    started: Instant,
}
impl Scope {
    pub(crate) fn new(stage: Stage) -> Self {
        Self {
            stage,
            started: Instant::now(),
        }
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        let nanos = self.started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        count(|metrics| {
            let stage = &mut metrics.stages[self.stage as usize];
            stage.calls += 1;
            stage.nanos = stage.nanos.saturating_add(nanos);
        });
    }
}
