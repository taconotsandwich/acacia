use acacia_audio_effects::cost::CostMeter;

use std::sync::atomic::{AtomicU64, Ordering};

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
