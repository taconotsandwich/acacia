use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioRecordedRenderBlock {
    pub mixer: u64,
    pub render_block: u64,
    pub render_frame: u64,
    pub dsp_sample: u64,
    pub frames: usize,
    pub max_frames: usize,
    pub sample_rate: u32,
    pub channels: u16,
    pub paused: bool,
}
test_access! {

#[derive(Default)]
struct Slot {
    ready: AtomicBool,
    mixer: AtomicU64,
    block: AtomicU64,
    frame: AtomicU64,
    sample: AtomicU64,
    frames: AtomicUsize,
    max_frames: AtomicUsize,
    format: AtomicU64,
}
}

test_access! {

pub(crate) struct Timeline {
    claimed: AtomicUsize,
    completed: AtomicUsize,
    slots: Box<[Slot]>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

const STOPPED: usize = 1 << (usize::BITS - 1);

impl std::fmt::Debug for Timeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Timeline")
            .field("capacity", &self.slots.len())
            .field(
                "claimed",
                &(self.claimed.load(Ordering::Acquire) & !STOPPED),
            )
            .finish()
    }
}

impl Timeline {
    test_access! {
        pub(crate) fn new(
            capacity: usize,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, acacia_audio_core::AudioError> {
            let storage = super::storage::reserve::<Self, Slot>(capacity, memory)?;
            Ok(Self {
                claimed: AtomicUsize::new(0),
                completed: AtomicUsize::new(0),
                slots: (0..capacity).map(|_| Slot::default()).collect(),
                _storage: storage,
            })
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.claimed.load(Ordering::Acquire) & STOPPED == 0
    }
    test_access! {

        pub(crate) fn stop(&self) {
            self.claimed.fetch_or(STOPPED, Ordering::AcqRel);
        }
    }

    pub(crate) fn has_inflight(&self) -> bool {
        self.completed.load(Ordering::Acquire) < (self.claimed.load(Ordering::Acquire) & !STOPPED)
    }
    test_access! {

        pub(crate) fn claim(&self) -> Option<usize> {
            self.claimed
                .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                    if count < STOPPED - 1 {
                        Some(count + 1)
                    } else {
                        None
                    }
                })
                .ok()
        }
    }

    test_access! {

        pub(crate) fn finish(&self, index: usize, block: AudioRecordedRenderBlock) {
            let Some(slot) = self.slots.get(index) else {
                self.completed.fetch_add(1, Ordering::Release);
                return;
            };
            slot.mixer.store(block.mixer, Ordering::Relaxed);
            slot.block.store(block.render_block, Ordering::Relaxed);
            slot.frame.store(block.render_frame, Ordering::Relaxed);
            slot.sample.store(block.dsp_sample, Ordering::Relaxed);
            slot.frames.store(block.frames, Ordering::Relaxed);
            slot.max_frames.store(block.max_frames, Ordering::Relaxed);
            slot.format.store(
                u64::from(block.sample_rate)
                    | (u64::from(block.channels) << 32)
                    | (u64::from(block.paused) << 48),
                Ordering::Relaxed,
            );
            slot.ready.store(true, Ordering::Release);
            self.completed.fetch_add(1, Ordering::Release);
        }
    }

    test_access! {

        pub(crate) fn snapshot(&self) -> (Vec<AudioRecordedRenderBlock>, usize, usize) {
            let claimed = self.claimed.load(Ordering::Acquire) & !STOPPED;
            let mut pending = 0;
            let blocks = self
                .slots
                .iter()
                .take(claimed)
                .filter_map(|slot| {
                    if !slot.ready.load(Ordering::Acquire) {
                        pending += 1;
                        return None;
                    }
                    let format = slot.format.load(Ordering::Relaxed);
                    Some(AudioRecordedRenderBlock {
                        mixer: slot.mixer.load(Ordering::Relaxed),
                        render_block: slot.block.load(Ordering::Relaxed),
                        render_frame: slot.frame.load(Ordering::Relaxed),
                        dsp_sample: slot.sample.load(Ordering::Relaxed),
                        frames: slot.frames.load(Ordering::Relaxed),
                        max_frames: slot.max_frames.load(Ordering::Relaxed),
                        sample_rate: format as u32,
                        channels: (format >> 32) as u16,
                        paused: format & (1 << 48) != 0,
                    })
                })
                .collect();
            (blocks, pending, claimed.saturating_sub(self.slots.len()))
        }
    }
}
