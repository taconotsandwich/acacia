//! Opt-in frame-time summary reporter for benchmark runs (`feature = "frame-timing"`).
//!
//! Compiled out of shipped builds unless `acacia-winit/frame-timing` is enabled.
//! Activated at startup from [`LaunchValues`]:
//! - `bench.frametiming.samples`: positive measured frame count (required to arm).
//! - `bench.frametiming.warmup`: positive warm-up frame count (default `60`).

use std::time::{Duration, Instant};

use acacia_app::LaunchValues;

pub(crate) const LAUNCH_SAMPLES_KEY: &str = "bench.frametiming.samples";
pub(crate) const LAUNCH_WARMUP_KEY: &str = "bench.frametiming.warmup";
pub(crate) const DEFAULT_WARMUP_FRAMES: usize = 60;
pub(crate) const REPORT_PREFIX: &str = "ACACIA_FRAME_TIMING ";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FrameTimingSummary {
    pub(crate) median_ns: u64,
    pub(crate) p90_ns: u64,
    pub(crate) interval_ns: u64,
    pub(crate) samples: usize,
    pub(crate) warmup: usize,
}

impl FrameTimingSummary {
    pub(crate) fn to_log_line(self) -> String {
        format!(
            "{REPORT_PREFIX}median_ns={} p90_ns={} interval_ns={} samples={} warmup={}",
            self.median_ns, self.p90_ns, self.interval_ns, self.samples, self.warmup
        )
    }
}

pub(crate) struct FrameTimingReport {
    warmup: usize,
    warmup_done: usize,
    samples: usize,
    last_frame_start: Option<Instant>,
    costs_ns: Vec<u64>,
    intervals_ns: Vec<u64>,
    done: bool,
}

impl FrameTimingReport {
    pub(crate) fn from_launch_values(values: &LaunchValues) -> Option<Self> {
        let samples = values.get(LAUNCH_SAMPLES_KEY)?.trim().parse::<usize>().ok()?;
        let warmup = match values.get(LAUNCH_WARMUP_KEY) {
            Some(raw) => raw.trim().parse::<usize>().ok()?,
            None => DEFAULT_WARMUP_FRAMES,
        };
        Self::new(warmup, samples)
    }

    pub(crate) fn new(warmup: usize, samples: usize) -> Option<Self> {
        if warmup == 0 || samples == 0 {
            return None;
        }
        Some(Self {
            warmup,
            warmup_done: 0,
            samples,
            last_frame_start: None,
            costs_ns: Vec::with_capacity(samples),
            intervals_ns: Vec::with_capacity(samples),
            done: false,
        })
    }

    pub(crate) fn is_done(&self) -> bool {
        self.done
    }

    /// Record one rendered frame that started at `started` and finished presenting
    /// at `finished`. Returns the formatted summary line once, on the final sample.
    pub(crate) fn record_frame(&mut self, started: Instant, finished: Instant) -> Option<String> {
        if self.done {
            return None;
        }
        let previous = self.last_frame_start.replace(started);
        if self.warmup_done < self.warmup {
            self.warmup_done += 1;
            return None;
        }
        let cost_ns = duration_ns(finished.saturating_duration_since(started));
        let interval_ns = duration_ns(started.saturating_duration_since(previous.unwrap_or(started)));
        self.costs_ns.push(cost_ns);
        self.intervals_ns.push(interval_ns);
        if self.costs_ns.len() < self.samples {
            return None;
        }
        self.done = true;
        self.costs_ns.sort_unstable();
        self.intervals_ns.sort_unstable();
        let summary = FrameTimingSummary {
            median_ns: sorted_quantile(&self.costs_ns, 0.5),
            p90_ns: sorted_quantile(&self.costs_ns, 0.9),
            interval_ns: sorted_quantile(&self.intervals_ns, 0.5),
            samples: self.samples,
            warmup: self.warmup,
        };
        Some(summary.to_log_line())
    }
}

fn duration_ns(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

fn sorted_quantile(sorted: &[u64], quantile: f64) -> u64 {
    let index = ((sorted.len() - 1) as f64 * quantile).round() as usize;
    sorted[index]
}

#[cfg(test)]
#[path = "tests/frame_timing_report/mod.rs"]
mod tests;
