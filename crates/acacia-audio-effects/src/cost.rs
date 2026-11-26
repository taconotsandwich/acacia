//! Wall time the render thread spends, kept in atomics a control thread
//! reads, like the level meters.

use std::sync::atomic::{AtomicU64, Ordering, fence};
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
    /// The longest run in the current measurement window.
    pub max_micros: u64,
    /// Advances on explicit reset and when the underlying processor is rebuilt.
    pub window: u64,
    /// Number of completed measurements in this window, including zero durations.
    pub measurements: u64,
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

/// Measures one section of the render thread.
pub struct Stopwatch(ClockInstant);

enum ClockInstant {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    Native(Instant),
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    Browser(f64),
    #[cfg(any(test, feature = "test-support"))]
    Controlled(Duration),
}

impl Stopwatch {
    pub fn start() -> Self {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(now) = testing::now() {
            return Self(ClockInstant::Controlled(now));
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            Self(ClockInstant::Native(Instant::now()))
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            Self(ClockInstant::Browser(now_millis()))
        }
    }

    pub fn elapsed(&self) -> Duration {
        match self.0 {
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            ClockInstant::Native(started) => started.elapsed(),
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            ClockInstant::Browser(started) => {
                Duration::try_from_secs_f64((now_millis() - started) / 1_000.0).unwrap_or_default()
            }
            #[cfg(any(test, feature = "test-support"))]
            ClockInstant::Controlled(started) => testing::now()
                .expect("the controlled stopwatch must finish inside its clock scope")
                .saturating_sub(started),
        }
    }
}

/// Browsers read performance.now(), or Date.now() in a worklet scope that
/// does not provide the higher resolution clock.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function now_millis() { return globalThis.performance?.now() ?? Date.now(); }"
)]
unsafe extern "C" {
    fn now_millis() -> f64;
}

/// One producer records completed measurements. Resetting only advances the
/// requested window, so a control thread never clears fields under that producer.
/// Readers retry publication; the producer never waits or allocates.
#[derive(Debug)]
pub struct CostGroup<const N: usize> {
    requested: AtomicU64,
    published: AtomicU64,
    sequence: AtomicU64,
    values: [CostValues; N],
}

#[derive(Debug, Default)]
struct CostValues {
    measurements: AtomicU64,
    avg_nanos: AtomicU64,
    max_nanos: AtomicU64,
}

pub type CostMeter = CostGroup<1>;

#[derive(Debug)]
pub struct EffectMeter {
    pub cost: CostMeter,
    latency: AtomicU64,
}

impl Default for EffectMeter {
    fn default() -> Self {
        Self {
            cost: CostMeter::default(),
            latency: AtomicU64::new(u64::MAX),
        }
    }
}

impl EffectMeter {
    pub fn report_latency(&self, frames: usize) {
        self.latency.store(frames as u64, Ordering::Relaxed);
    }

    pub fn latency_frames(&self) -> Option<usize> {
        let latency = self.latency.load(Ordering::Relaxed);
        (latency != u64::MAX).then_some(latency as usize)
    }

    pub fn reset(&self) {
        self.cost.reset();
        self.latency.store(u64::MAX, Ordering::Relaxed);
    }
}

impl<const N: usize> Default for CostGroup<N> {
    fn default() -> Self {
        Self {
            requested: AtomicU64::new(0),
            published: AtomicU64::new(0),
            sequence: AtomicU64::new(0),
            values: std::array::from_fn(|_| CostValues::default()),
        }
    }
}

impl<const N: usize> CostGroup<N> {
    pub fn window(&self) -> u64 {
        self.requested.load(Ordering::Acquire)
    }

    pub fn reset(&self) -> u64 {
        self.requested
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    pub fn record_all(&self, window: u64, elapsed: [Option<Duration>; N]) {
        if window != self.window() {
            return;
        }
        // Exactly one producer publishes; reset only advances the request.
        self.sequence.fetch_add(1, Ordering::AcqRel);
        // Pair with the reader's acquire fence through the atomic data fields.
        fence(Ordering::Release);
        let same = self.published.load(Ordering::Relaxed) == window;
        for (value, elapsed) in self.values.iter().zip(elapsed) {
            value.record(elapsed, same);
        }
        self.published.store(window, Ordering::Relaxed);
        self.sequence.fetch_add(1, Ordering::Release);
    }

    pub fn read_all(&self) -> [CpuCost; N] {
        loop {
            let window = self.window();
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let published = self.published.load(Ordering::Relaxed);
            let values = std::array::from_fn(|index| self.values[index].read(window));
            fence(Ordering::Acquire);
            if before == self.sequence.load(Ordering::Relaxed) && window == self.window() {
                return if published == window {
                    values
                } else {
                    [CpuCost {
                        window,
                        ..CpuCost::default()
                    }; N]
                };
            }
        }
    }
}

impl CostGroup<1> {
    pub fn record(&self, window: u64, elapsed: Duration) {
        self.record_all(window, [Some(elapsed)]);
    }

    pub fn read(&self) -> CpuCost {
        self.read_all()[0]
    }
}

impl CostValues {
    fn record(&self, elapsed: Option<Duration>, same: bool) {
        let Some(elapsed) = elapsed else {
            if !same {
                self.avg_nanos.store(0, Ordering::Relaxed);
                self.max_nanos.store(0, Ordering::Relaxed);
                self.measurements.store(0, Ordering::Relaxed);
            }
            return;
        };
        let max = if same {
            self.max_nanos.load(Ordering::Relaxed)
        } else {
            0
        };
        let avg = if same {
            self.avg_nanos.load(Ordering::Relaxed)
        } else {
            0
        };
        let count = if same {
            self.measurements.load(Ordering::Relaxed)
        } else {
            0
        };
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        let avg = if max == 0 {
            nanos
        } else if nanos >= avg {
            avg + (nanos - avg) / 16
        } else {
            avg - (avg - nanos) / 16
        };
        self.avg_nanos.store(avg, Ordering::Relaxed);
        self.max_nanos.store(max.max(nanos), Ordering::Relaxed);
        self.measurements
            .store(count.saturating_add(1), Ordering::Relaxed);
    }

    fn read(&self, window: u64) -> CpuCost {
        CpuCost {
            window,
            measurements: self.measurements.load(Ordering::Relaxed),
            avg_micros: micros(self.avg_nanos.load(Ordering::Relaxed)),
            max_micros: micros(self.max_nanos.load(Ordering::Relaxed)),
        }
    }
}

/// Whole microseconds, rounded to the nearest.
fn micros(nanos: u64) -> u64 {
    nanos.saturating_add(500) / 1_000
}

#[cfg(test)]
#[path = "tests/cost.rs"]
mod tests;
