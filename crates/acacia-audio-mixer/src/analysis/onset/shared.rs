use super::{OnsetEvent, OnsetSnapshot};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

#[derive(Debug)]
pub struct OnsetShared {
    sequence: AtomicU64,
    levels: [AtomicU32; 3],
    sample_rate: AtomicU32,
    counters: [AtomicU64; 4],
    pub(super) reset: AtomicBool,
    events: crossbeam_channel::Receiver<OnsetEvent>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}
test_access! {

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct State {
    sequence: u64,
    levels: [u32; 3],
    sample_rate: u32,
    counters: [u64; 4],
    reset: bool,
}
}

impl State {
    pub(super) fn valid(&self, sample_rate: u32) -> bool {
        self.sequence & 1 == 0
            && (self.sequence == 0 || self.sample_rate == sample_rate)
            && self
                .levels
                .iter()
                .copied()
                .map(f32::from_bits)
                .all(|value| value.is_finite() && value >= 0.0)
            && self.counters[3] <= self.counters[1]
            && self.counters[2] <= self.counters[0]
    }
}

impl OnsetShared {
    test_access! {
        pub(super) fn snapshot(&self) -> State {
            State {
                sequence: self.sequence.load(Ordering::Relaxed),
                levels: self
                    .levels
                    .each_ref()
                    .map(|slot| slot.load(Ordering::Relaxed)),
                sample_rate: self.sample_rate.load(Ordering::Relaxed),
                counters: self
                    .counters
                    .each_ref()
                    .map(|slot| slot.load(Ordering::Relaxed)),
                reset: self.reset.load(Ordering::Acquire),
            }
        }
    }

    pub(super) fn restore(&self, state: State) {
        // Replay emits only events admitted during the captured interval.
        // Its decision trace preserves overflow caused by earlier queued events.
        self.clear_events();
        for (slot, value) in self.levels.iter().zip(state.levels) {
            slot.store(value, Ordering::Relaxed);
        }
        for (slot, value) in self.counters.iter().zip(state.counters) {
            slot.store(value, Ordering::Relaxed);
        }
        self.sample_rate.store(state.sample_rate, Ordering::Relaxed);
        self.sequence.store(state.sequence, Ordering::Release);
        self.reset.store(state.reset, Ordering::Release);
    }

    pub(super) fn new(
        events: crossbeam_channel::Receiver<OnsetEvent>,
        reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    ) -> Self {
        Self {
            sequence: AtomicU64::new(0),
            levels: std::array::from_fn(|_| AtomicU32::new(0)),
            sample_rate: AtomicU32::new(0),
            counters: std::array::from_fn(|_| AtomicU64::new(0)),
            reset: AtomicBool::new(false),
            events,
            _reservation: reservation,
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

    pub fn read(&self) -> Option<OnsetSnapshot> {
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

    pub fn poll(&self) -> Option<OnsetEvent> {
        self.events.try_recv().ok()
    }
    pub fn request_reset(&self) {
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
