//! Wall time the render thread spends, kept in atomics a control thread
//! reads, like the level meters.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::Instant;

/// How long a section of the render thread takes each time it runs: the
/// whole mix in `AudioDiagnosticsSnapshot`, one effect's `process` call in
/// `AudioMixer::effect_cost`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CpuCost {
    /// Moving average over roughly the last sixteen runs.
    pub avg_micros: u64,
    /// The longest single run since the output started, or since the
    /// effect went into its slot.
    pub max_micros: u64,
}

/// Measures one section of the render thread.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub(crate) struct Stopwatch(Instant);

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
impl Stopwatch {
    pub(crate) fn start() -> Self {
        Self(Instant::now())
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Browsers have no `Instant`: the web build reads `performance.now()` in
/// milliseconds, or the coarser `Date.now()` in a worklet scope without it,
/// as the AudioWorkletGlobalScope of the pinned Chrome for Testing 157 is,
/// so its costs there have at best the resolution the browser grants.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) struct Stopwatch(f64);

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
impl Stopwatch {
    pub(crate) fn start() -> Self {
        Self(now_millis())
    }

    pub(crate) fn elapsed(&self) -> Duration {
        Duration::try_from_secs_f64((now_millis() - self.0) / 1_000.0).unwrap_or_default()
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function now_millis() { return globalThis.performance?.now() ?? Date.now(); }"
)]
unsafe extern "C" {
    fn now_millis() -> f64;
}

/// The running cost of one section, written by the render thread. The
/// average is kept in nanoseconds so a steady cost is reached exactly
/// instead of stalling short of it in whole microseconds.
#[derive(Debug, Default)]
pub(crate) struct CostMeter {
    avg_nanos: AtomicU64,
    max_nanos: AtomicU64,
}

impl CostMeter {
    /// Fold in one run: the first that takes measurable time seeds the
    /// average, and each later one moves it a sixteenth of the way.
    pub(crate) fn record(&self, elapsed: Duration) {
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let max = self.max_nanos.load(Ordering::Relaxed);
        let avg = self.avg_nanos.load(Ordering::Relaxed);
        let avg = if max == 0 {
            nanos
        } else if nanos >= avg {
            avg + (nanos - avg) / 16
        } else {
            avg - (avg - nanos) / 16
        };
        self.avg_nanos.store(avg, Ordering::Relaxed);
        self.max_nanos.store(max.max(nanos), Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> CpuCost {
        CpuCost {
            avg_micros: micros(self.avg_nanos.load(Ordering::Relaxed)),
            max_micros: micros(self.max_nanos.load(Ordering::Relaxed)),
        }
    }

    pub(crate) fn reset(&self) {
        self.avg_nanos.store(0, Ordering::Relaxed);
        self.max_nanos.store(0, Ordering::Relaxed);
    }
}

/// Whole microseconds, rounded to the nearest.
fn micros(nanos: u64) -> u64 {
    nanos.saturating_add(500) / 1_000
}

#[cfg(test)]
#[path = "../tests/mixer/cost.rs"]
mod tests;
