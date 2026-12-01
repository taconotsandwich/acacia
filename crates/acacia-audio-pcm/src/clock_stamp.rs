//! Lock-free sequence lock pairing captured frame count with DSP sample timestamp.

use std::sync::atomic::{AtomicU64, Ordering, fence};

/// Pair `(captured, dsp_sample)` written on the audio thread and read without
/// blocking on the game thread.
#[derive(Default)]
pub struct ClockStamp {
    sequence: AtomicU64,
    captured: AtomicU64,
    dsp_sample: AtomicU64,
}

impl ClockStamp {
    pub fn store(&self, captured: u64, dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.captured.store(captured, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(2), Ordering::Release);
    }

    pub fn load(&self) -> (u64, u64) {
        loop {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let captured = self.captured.load(Ordering::Relaxed);
            let dsp_sample = self.dsp_sample.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return (captured, dsp_sample);
            }
        }
    }
}
