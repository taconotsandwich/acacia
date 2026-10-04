use acacia_ecs::Resource;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

pub struct DspClock {
    samples: AtomicU64,
    sample_rate: u32,
    paused: Arc<AtomicBool>,
    manual_output: Arc<AtomicBool>,
    pub(crate) session: Arc<crate::session::Session>,
    /// Frames between a render and the speaker, as the output stream sees it.
    output_latency: AtomicU64,
}

impl std::fmt::Debug for DspClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DspClock")
            .field("samples", &self.samples.load(Ordering::Acquire))
            .field("sample_rate", &self.sample_rate)
            .field("paused", &self.paused.load(Ordering::Acquire))
            .field("output_latency", &self.output_latency_frames())
            .finish()
    }
}

impl DspClock {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            samples: AtomicU64::new(0),
            sample_rate,
            paused: Arc::new(AtomicBool::new(false)),
            manual_output: Arc::new(AtomicBool::new(false)),
            session: Arc::default(),
            output_latency: AtomicU64::new(0),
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
            manual_output: Arc::clone(&self.manual_output),
            session: Arc::clone(&self.session),
            output_latency: AtomicU64::new(0),
        }
    }

    pub(crate) fn advance_rendered(&self, frames: u64) {
        self.samples.fetch_add(frames, Ordering::Release);
    }
    pub(crate) fn set_replay_sample(&self, sample: u64) {
        self.samples.store(sample, Ordering::Release);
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
        if !self.is_paused() {
            self.samples.fetch_add(frames, Ordering::Release);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.manually_paused() || (!self.manual_output() && self.session.suspended())
    }

    pub(crate) fn manual_output(&self) -> bool {
        self.manual_output.load(Ordering::Acquire)
    }

    pub(crate) fn set_manual_output(&self, manual: bool) {
        if self.manual_output.swap(manual, Ordering::AcqRel) != manual {
            self.session.output_mode_changed();
        }
    }

    pub(crate) fn manually_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    /// The estimated frames between a sample the mixer renders now and the
    /// device playing it: the prepared blocks queued ahead of the device
    /// callback, the callback's own buffer, and the backend's playback delay
    /// when available. All frames use the mixer rate. Zero without an output stream.
    pub fn output_latency_frames(&self) -> u64 {
        self.output_latency.load(Ordering::Relaxed)
    }

    pub fn output_latency_seconds(&self) -> f64 {
        self.output_latency_frames() as f64 / f64::from(self.sample_rate)
    }

    pub(crate) fn set_output_latency_frames(&self, frames: u64) {
        self.output_latency.store(frames, Ordering::Relaxed);
    }
}

impl Resource for DspClock {}

#[cfg(test)]
#[path = "../tests/clock/dsp_clock/mod.rs"]
mod tests;
