use acacia_ecs::Resource;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

pub struct DspClock {
    samples: AtomicU64,
    sample_rate: u32,
    paused: Arc<AtomicBool>,
}

impl std::fmt::Debug for DspClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DspClock")
            .field("samples", &self.samples.load(Ordering::Acquire))
            .field("sample_rate", &self.sample_rate)
            .field("paused", &self.paused.load(Ordering::Acquire))
            .finish()
    }
}

impl DspClock {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            samples: AtomicU64::new(0),
            sample_rate,
            paused: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn current_samples(&self) -> u64 {
        self.samples.load(Ordering::Acquire)
    }

    pub(crate) fn render_clock(&self) -> Self {
        Self {
            samples: AtomicU64::new(self.current_samples()),
            sample_rate: self.sample_rate,
            paused: Arc::clone(&self.paused),
        }
    }

    pub(crate) fn advance_rendered(&self, frames: u64) {
        self.samples.fetch_add(frames, Ordering::Release);
    }

    /// The clock's sample rate (Hz).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn current_seconds(&self) -> f64 {
        self.current_samples() as f64 / self.sample_rate as f64
    }

    pub fn samples_from_seconds(&self, seconds: f64) -> u64 {
        (seconds * self.sample_rate as f64) as u64
    }

    /// Advance the clock by `frames` samples. No-op when paused.
    pub fn advance(&self, frames: u64) {
        if !self.paused.load(Ordering::Acquire) {
            self.samples.fetch_add(frames, Ordering::Release);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }
}

impl Resource for DspClock {}

#[cfg(test)]
#[path = "../tests/clock/dsp_clock/mod.rs"]
mod tests;
