use acacia_ecs::Resource;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub struct DspClock {
    samples: AtomicU64,
    sample_rate: u32,
    paused: AtomicBool,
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
            paused: AtomicBool::new(false),
        }
    }

    pub fn current_samples(&self) -> u64 {
        self.samples.load(Ordering::Acquire)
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
mod tests {
    use super::DspClock;

    #[test]
    fn starts_at_zero() {
        let clock = DspClock::new(48000);
        assert_eq!(clock.current_samples(), 0);
    }

    #[test]
    fn advance_increments() {
        let clock = DspClock::new(48000);
        clock.advance(480);
        assert_eq!(clock.current_samples(), 480);
    }

    #[test]
    fn advance_accumulates() {
        let clock = DspClock::new(48000);
        clock.advance(480);
        clock.advance(480);
        assert_eq!(clock.current_samples(), 960);
    }

    #[test]
    fn pause_prevents_advance() {
        let clock = DspClock::new(48000);
        clock.set_paused(true);
        clock.advance(480);
        assert_eq!(clock.current_samples(), 0);
    }

    #[test]
    fn resume_works() {
        let clock = DspClock::new(48000);
        clock.set_paused(true);
        clock.advance(480);
        clock.set_paused(false);
        clock.advance(480);
        assert_eq!(clock.current_samples(), 480);
    }

    #[test]
    fn seconds_accuracy() {
        let clock = DspClock::new(48000);
        clock.advance(48000);
        let seconds = clock.current_seconds();
        assert!((seconds - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn samples_from_seconds_round_trip() {
        let clock = DspClock::new(48000);
        assert_eq!(clock.samples_from_seconds(1.0), 48000);
    }

    #[test]
    fn is_paused_reflects_state() {
        let clock = DspClock::new(48000);
        assert!(!clock.is_paused());
        clock.set_paused(true);
        assert!(clock.is_paused());
    }
}
