use super::{OnsetEvent, OnsetSnapshot};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

#[derive(Debug)]
pub(crate) struct OnsetShared {
    sequence: AtomicU64,
    levels: [AtomicU32; 3],
    sample_rate: AtomicU32,
    counters: [AtomicU64; 4],
    pub(super) reset: AtomicBool,
    events: crossbeam_channel::Receiver<OnsetEvent>,
}

impl OnsetShared {
    pub(super) fn new(events: crossbeam_channel::Receiver<OnsetEvent>) -> Self {
        Self {
            sequence: AtomicU64::new(0),
            levels: std::array::from_fn(|_| AtomicU32::new(0)),
            sample_rate: AtomicU32::new(0),
            counters: std::array::from_fn(|_| AtomicU64::new(0)),
            reset: AtomicBool::new(false),
            events,
        }
    }

    pub(super) fn publish(&self, snapshot: OnsetSnapshot) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (slot, level) in
            self.levels
                .iter()
                .zip([snapshot.flux, snapshot.threshold, snapshot.rms])
        {
            slot.store(level.to_bits(), Ordering::Relaxed);
        }
        for (slot, count) in self.counters.iter().zip([
            snapshot.dsp_sample,
            snapshot.onset_count,
            snapshot.last_onset_sample,
            snapshot.dropped_events,
        ]) {
            slot.store(count, Ordering::Relaxed);
        }
        self.sample_rate
            .store(snapshot.sample_rate, Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(2), Ordering::Release);
    }

    pub(crate) fn read(&self) -> Option<OnsetSnapshot> {
        for _ in 0..1024 {
            let before = self.sequence.load(Ordering::Acquire);
            if before == 0 {
                return None;
            }
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let levels = self
                .levels
                .each_ref()
                .map(|slot| f32::from_bits(slot.load(Ordering::Relaxed)));
            let counters = self
                .counters
                .each_ref()
                .map(|slot| slot.load(Ordering::Relaxed));
            let sample_rate = self.sample_rate.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return Some(OnsetSnapshot {
                    flux: levels[0],
                    threshold: levels[1],
                    rms: levels[2],
                    sample_rate,
                    dsp_sample: counters[0],
                    sequence: before / 2,
                    onset_count: counters[1],
                    last_onset_sample: counters[2],
                    dropped_events: counters[3],
                });
            }
        }
        None
    }

    pub(crate) fn poll(&self) -> Option<OnsetEvent> {
        self.events.try_recv().ok()
    }
    pub(crate) fn request_reset(&self) {
        self.reset.store(true, Ordering::Release);
    }
    pub(super) fn clear_events(&self) {
        for _ in 0..self.events.capacity().unwrap_or(0) {
            if self.poll().is_none() {
                break;
            }
        }
    }
}
