use crate::{AudioPcmRead, AudioPcmReadInternal};
use acacia_audio_clock::DspClock;
use acacia_audio_core::memory::{AudioMemoryInternal, MemoryReservation};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::DspSnapshotError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, fence};

#[derive(Clone, Copy)]
struct PcmBlock {
    frames: usize,
    timestamp: AudioPcmRead,
}

#[derive(Default)]
pub(crate) struct PcmRingShared {
    stamp: ClockStamp,
    overflow_frames: AtomicU64,
    overflows: AtomicU64,
    discontinuous: AtomicBool,
    replay_source_frame: AtomicU64,
    replay_has_source_frame: AtomicBool,
    _reservation: Option<MemoryReservation>,
}

#[derive(Default)]
struct ClockStamp {
    sequence: AtomicU64,
    captured: AtomicU64,
    dsp_sample: AtomicU64,
}

impl ClockStamp {
    fn store(&self, captured: u64, dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.captured.store(captured, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(2), Ordering::Release);
    }

    fn load(&self) -> (u64, u64) {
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

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct PcmPosition {
    pub(crate) captured: u64,
}

pub(crate) struct PcmWriter {
    producer: rtrb::Producer<f32>,
    blocks: rtrb::Producer<PcmBlock>,
    device_frames: u64,
    channels: usize,
    captured: u64,
    last_source_frame: Option<u64>,
    shared: Arc<PcmRingShared>,
    _ring_reservation: Option<Arc<MemoryReservation>>,
}

impl PcmWriter {
    pub(crate) fn write_stamped_observed(
        &mut self,
        block: &[f32],
        mut timestamp: AudioPcmRead,
        accept: impl FnOnce(usize, usize) -> usize,
    ) {
        let frames = block.len() / self.channels;
        if frames == 0 {
            return;
        }
        timestamp.discontinuous |= self.shared.discontinuous.swap(false, Ordering::AcqRel);
        let block = &block[..frames * self.channels];
        let room = if self.blocks.slots() == 0 {
            0
        } else {
            self.producer.slots() / self.channels
        };
        let pushed = accept(frames, frames.min(room)).min(frames).min(room);
        let (_, remainder) = self
            .producer
            .push_partial_slice(&block[..pushed * self.channels]);
        debug_assert!(remainder.is_empty());
        if pushed > 0 {
            self.last_source_frame = Some(timestamp.source_frame.saturating_add(pushed as u64));
            self.blocks
                .push(PcmBlock {
                    frames: pushed,
                    timestamp,
                })
                .expect("the sole producer reserved a metadata slot");
        }
        self.device_frames = self.device_frames.saturating_add(frames as u64);
        if pushed < frames {
            let dropped = (frames - pushed) as u64;
            self.shared
                .overflow_frames
                .fetch_add(dropped, Ordering::Relaxed);
            self.shared.overflows.fetch_add(1, Ordering::Relaxed);
        }
        self.captured = self.captured.saturating_add(pushed as u64);
        self.shared.stamp.store(self.captured, timestamp.dsp_sample);
    }

    #[cfg(test)]
    pub(crate) fn write_stamped(&mut self, block: &[f32], timestamp: AudioPcmRead) {
        self.write_stamped_observed(block, timestamp, |_, accepted| accepted);
    }

    pub(crate) fn pcm_checkpoint(&self) -> Result<PcmWriterCheckpoint, DspSnapshotError> {
        Ok(PcmWriterCheckpoint {
            channels: self.channels,
            device_frames: self.device_frames,
            captured: self.captured,
            last_source_frame: self.last_source_frame,
            dsp_sample: self.shared.stamp.load().1,
            overflow_frames: self.shared.overflow_frames.load(Ordering::Relaxed),
            overflows: self.shared.overflows.load(Ordering::Relaxed),
            discontinuous: self.shared.discontinuous.load(Ordering::Acquire),
        })
    }

    pub(crate) fn restore_pcm_checkpoint(
        &mut self,
        state: PcmWriterCheckpoint,
    ) -> Result<(), DspSnapshotError> {
        if self.channels != state.channels
            || state.captured > state.device_frames
            || (state.captured == 0) != state.last_source_frame.is_none()
            || self.device_frames != 0
            || self.captured != 0
            || self.producer.slots() != self.producer.buffer().capacity()
            || self.blocks.slots() != self.blocks.buffer().capacity()
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.device_frames = state.device_frames;
        self.captured = state.captured;
        self.last_source_frame = state.last_source_frame;
        self.shared.stamp.store(state.captured, state.dsp_sample);
        self.shared
            .overflow_frames
            .store(state.overflow_frames, Ordering::Relaxed);
        self.shared
            .overflows
            .store(state.overflows, Ordering::Relaxed);
        self.shared
            .discontinuous
            .store(state.discontinuous, Ordering::Release);
        self.shared
            .replay_source_frame
            .store(state.last_source_frame.unwrap_or(0), Ordering::Relaxed);
        self.shared
            .replay_has_source_frame
            .store(state.last_source_frame.is_some(), Ordering::Release);
        Ok(())
    }
}

pub(crate) struct PcmReader {
    consumer: rtrb::Consumer<f32>,
    blocks: rtrb::Consumer<PcmBlock>,
    pending: Option<PcmBlock>,
    offset: usize,
    next_source_frame: Option<u64>,
    sample_rate: u32,
    channels: usize,
    shared: Arc<PcmRingShared>,
    _ring_reservation: Option<Arc<MemoryReservation>>,
}

impl PcmReader {
    pub(crate) fn available_frames(&self) -> usize {
        self.consumer.slots() / self.channels
    }

    pub(crate) fn overflow_frames(&self) -> u64 {
        self.shared.overflow_frames.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn shared(&self) -> &Arc<PcmRingShared> {
        &self.shared
    }

    #[cfg(test)]
    pub(crate) fn position(&self) -> PcmPosition {
        PcmPosition {
            captured: self.shared.stamp.load().0,
        }
    }

    fn peek(&mut self) -> Option<AudioPcmRead> {
        if self.pending.is_none() {
            self.pending = self.blocks.pop().ok();
            self.offset = 0;
        }
        let packet = self.pending?;
        let mut timestamp = packet
            .timestamp
            .advance(self.offset as f64, self.sample_rate);
        let next_source_frame = self
            .next_source_frame
            .or_else(|| {
                self.shared
                    .replay_has_source_frame
                    .load(Ordering::Acquire)
                    .then(|| self.shared.replay_source_frame.load(Ordering::Relaxed))
            })
            .unwrap_or(timestamp.source_frame);
        timestamp.dropped_frames = timestamp.source_frame.saturating_sub(next_source_frame);
        timestamp.discontinuous = timestamp.source_frame != next_source_frame
            || (self.offset == 0 && packet.timestamp.discontinuous);
        Some(timestamp)
    }

    pub(crate) fn pop_frames(&mut self, output: &mut [f32]) -> AudioPcmRead {
        if output.len() < self.channels {
            return AudioPcmRead::default();
        }
        let Some(mut timestamp) = self.peek() else {
            return AudioPcmRead::default();
        };
        let packet = self.pending.expect("peek claimed a block");
        let frames = (output.len() / self.channels).min(packet.frames - self.offset);
        let samples = frames * self.channels;
        let (popped, _) = self.consumer.pop_partial_slice(&mut output[..samples]);
        debug_assert_eq!(popped.len(), samples);
        self.offset += frames;
        self.next_source_frame = Some(timestamp.source_frame.saturating_add(frames as u64));
        if self.offset == packet.frames {
            self.pending = None;
        }
        timestamp.frames = frames;
        timestamp
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) struct PcmWriterCheckpoint {
    pub(crate) channels: usize,
    pub(crate) device_frames: u64,
    pub(crate) captured: u64,
    pub(crate) last_source_frame: Option<u64>,
    pub(crate) dsp_sample: u64,
    pub(crate) overflow_frames: u64,
    pub(crate) overflows: u64,
    pub(crate) discontinuous: bool,
}

pub(crate) fn pcm_ring(
    capacity_frames: usize,
    capacity_blocks: usize,
    channels: usize,
    sample_rate: u32,
    _clock: Arc<DspClock>,
    memory: Option<&AudioMemory>,
) -> Result<(PcmWriter, PcmReader), AudioError> {
    let channels = channels.max(1);
    let capacity_blocks = capacity_blocks.max(1);
    let samples = capacity_frames
        .max(1)
        .checked_mul(channels)
        .ok_or_else(storage_error)?;
    let sample_bytes = samples
        .checked_mul(size_of::<f32>())
        .ok_or_else(storage_error)?;
    let block_bytes = capacity_blocks
        .checked_mul(size_of::<PcmBlock>())
        .ok_or_else(storage_error)?;
    let bytes = sample_bytes
        .checked_add(block_bytes)
        .and_then(|bytes| {
            bytes.checked_add(
                size_of::<rtrb::RingBuffer<f32>>()
                    + size_of::<rtrb::RingBuffer<PcmBlock>>()
                    + size_of::<MemoryReservation>()
                    + size_of::<PcmRingShared>(),
            )
        })
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(storage_error)?;
    let mut reservation = memory
        .map(|memory| memory.reserve(AudioMemoryCategory::Analysis, bytes as u64))
        .transpose()?;
    let shared_reservation = reservation
        .as_mut()
        .map(|reservation| reservation.split(size_of::<PcmRingShared>() as u64));
    let ring_reservation = reservation.map(Arc::new);
    let (producer, consumer) = rtrb::RingBuffer::new(samples);
    let (block_tx, block_rx) = rtrb::RingBuffer::new(capacity_blocks);
    let shared = Arc::new(PcmRingShared {
        _reservation: shared_reservation,
        ..Default::default()
    });
    Ok((
        PcmWriter {
            producer,
            blocks: block_tx,
            device_frames: 0,
            channels,
            captured: 0,
            last_source_frame: None,
            shared: Arc::clone(&shared),
            _ring_reservation: ring_reservation.clone(),
        },
        PcmReader {
            consumer,
            blocks: block_rx,
            pending: None,
            offset: 0,
            next_source_frame: None,
            sample_rate: sample_rate.max(1),
            channels,
            shared,
            _ring_reservation: ring_reservation,
        },
    ))
}

fn storage_error() -> AudioError {
    AudioError::InvalidParameter {
        name: "PCM ring memory",
        reason: "allocation capacity overflows",
    }
}

#[cfg(test)]
#[path = "tests/ring_checkpoint.rs"]
mod checkpoint_tests;
