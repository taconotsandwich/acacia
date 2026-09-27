use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

/// The last rendered grain block. VoiceMonitor reports the generator's elapsed
/// time; this reports its independent source playhead and grain pool occupancy.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct GranularStatus {
    pub playhead_seconds: f64,
    pub active_grains: u32,
    pub dropped_grains: u64,
}

#[derive(Debug, Default)]
struct Shared {
    sequence: AtomicU32,
    position: AtomicU64,
    active: AtomicU32,
    dropped: AtomicU64,
}

#[derive(Debug, Default, Clone)]
pub struct GranularMonitor(Arc<Shared>);

impl GranularMonitor {
    pub fn read(&self) -> GranularStatus {
        loop {
            let before = self.0.sequence.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let value = GranularStatus {
                playhead_seconds: f64::from_bits(self.0.position.load(Ordering::Relaxed)),
                active_grains: self.0.active.load(Ordering::Relaxed),
                dropped_grains: self.0.dropped.load(Ordering::Relaxed),
            };
            std::sync::atomic::fence(Ordering::Acquire);
            if before == self.0.sequence.load(Ordering::Relaxed) {
                return value;
            }
        }
    }

    pub(super) fn publish(&self, status: GranularStatus) {
        self.0.sequence.fetch_add(1, Ordering::AcqRel);
        self.0
            .position
            .store(status.playhead_seconds.to_bits(), Ordering::Relaxed);
        self.0.active.store(status.active_grains, Ordering::Relaxed);
        self.0
            .dropped
            .store(status.dropped_grains, Ordering::Relaxed);
        self.0.sequence.fetch_add(1, Ordering::Release);
    }
}
