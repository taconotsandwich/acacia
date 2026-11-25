use super::{AudioCommandDisposition, RecordedMixerState};
use acacia_audio_capture_api::AudioCheckpointStatus;
use acacia_audio_capture_api::Receipt;
use acacia_audio_mixer::mixer::MixerEngine;
use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicUsize, Ordering},
    },
};

#[cfg(feature = "test-support")]
pub mod analyzers;
#[cfg(not(feature = "test-support"))]
mod analyzers;
#[cfg(feature = "test-support")]
pub mod graphs;
#[cfg(not(feature = "test-support"))]
mod graphs;
#[cfg(feature = "test-support")]
pub mod groups;
#[cfg(not(feature = "test-support"))]
pub(crate) mod groups;
#[cfg(feature = "test-support")]
pub mod queue;
#[cfg(not(feature = "test-support"))]
mod queue;
#[cfg(feature = "test-support")]
pub mod samples;
#[cfg(not(feature = "test-support"))]
mod samples;
#[cfg(feature = "test-support")]
pub mod streams;
#[cfg(not(feature = "test-support"))]
mod streams;
#[cfg(feature = "test-support")]
pub mod transitions;
#[cfg(not(feature = "test-support"))]
mod transitions;
pub use groups::RecordedGroupCheckpoint;
pub(crate) use samples::Samples;

test_access! {

#[derive(Debug)]
pub(crate) struct Checkpoint {
    bytes: Box<[AtomicU8]>,
    length: AtomicUsize,
    compensation_length: AtomicUsize,
    graphs_length: AtomicUsize,
    analyzers_length: AtomicUsize,
    retained_bytes: AtomicUsize,
    samples: Samples,
    streams: streams::Streams,
    analyzers: analyzers::Analyzers,
    groups: groups::Groups,
    transitions: transitions::Transitions,
    state: AtomicU8,
    pub(crate) receipt: Arc<Receipt>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl acacia_audio_capture_api::CheckpointCapture<MixerEngine> for Checkpoint {
    fn capture(&self, engine: &mut MixerEngine) {
        Checkpoint::capture(self, engine);
    }
}

impl Checkpoint {
    pub(super) fn new(
        capacity: usize,
        inputs: Arc<acacia_audio_capture_api::observations::InputCaptureBuffer>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage =
            acacia_audio_capture_api::storage::reserve::<Self, AtomicU8>(capacity, memory)?;
        Ok(Self {
            bytes: (0..capacity).map(|_| AtomicU8::new(0)).collect(),
            length: AtomicUsize::new(0),
            compensation_length: AtomicUsize::new(0),
            graphs_length: AtomicUsize::new(0),
            analyzers_length: AtomicUsize::new(0),
            retained_bytes: AtomicUsize::new(0),
            samples: Samples::new(memory)?,
            streams: streams::Streams::new(Arc::clone(&inputs), memory)?,
            analyzers: analyzers::Analyzers::new(inputs, memory)?,
            groups: groups::Groups::new(memory)?,
            transitions: transitions::Transitions::new(memory)?,
            state: AtomicU8::new(0),
            receipt: Arc::new(Receipt::new(memory)?),
            _storage: storage,
        })
    }
    test_access! {

        pub(crate) fn capture(&self, mixer: &mut MixerEngine) {
            let retained = Samples::bytes(mixer)
                .and_then(|bytes| bytes.checked_add(groups::Groups::bytes(mixer)))
                .and_then(|bytes| bytes.checked_add(transitions::Transitions::bytes(mixer)))
                .unwrap_or(usize::MAX);
            if retained > self.bytes.len() {
                self.retained_bytes
                    .store(self.bytes.len(), Ordering::Relaxed);
                self.state.store(3, Ordering::Release);
                return;
            }
            self.retained_bytes.store(retained, Ordering::Relaxed);
            let available = self.bytes.len() - retained;
            let compensation_length = match mixer
                .checkpoint_compensation()
                .map(|value| value.snapshot_size())
                .transpose()
            {
                Ok(length) => length.unwrap_or(0),
                Err(_) => {
                    self.state.store(2, Ordering::Release);
                    return;
                }
            };
            graphs::prepare(mixer);
            let graphs_length = match graphs::size(mixer) {
                Ok(length) => length,
                Err(_) => {
                    self.state.store(2, Ordering::Release);
                    return;
                }
            };
            let analyzers_length = match analyzers::size(mixer) {
                Ok(length) => length,
                Err(_) => {
                    self.state.store(2, Ordering::Release);
                    return;
                }
            };
            if compensation_length
                .saturating_add(graphs_length)
                .saturating_add(analyzers_length)
                > available
            {
                self.length.store(available, Ordering::Relaxed);
                self.state.store(3, Ordering::Release);
                return;
            }
            if !self.streams.attach(mixer)
                || !self.analyzers.attach(mixer)
                || !self.groups.capture(mixer)
                || !self.transitions.capture(mixer)
            {
                self.state.store(2, Ordering::Release);
                return;
            }
            let mut writer = BufferWriter {
                bytes: &self.bytes[..available],
                length: 0,
            };
            let supported = mixer.checkpoint_compensation().is_none_or(|value| {
                value
                    .write_snapshot(&mut writer)
                    .is_ok_and(|written| written == compensation_length)
            }) && graphs::write(mixer, &mut writer).is_ok()
                && analyzers::write(mixer, &mut writer).is_ok()
                && crate::mixer_state::write_checkpoint(mixer, &mut writer, &self.samples);
            let state = if !supported {
                2
            } else if writer.length > available {
                3
            } else {
                1
            };
            self.length
                .store(writer.length.min(available), Ordering::Relaxed);
            self.compensation_length
                .store(compensation_length, Ordering::Relaxed);
            self.graphs_length.store(graphs_length, Ordering::Relaxed);
            self.analyzers_length
                .store(analyzers_length, Ordering::Relaxed);
            self.state.store(state, Ordering::Release);
        }
    }
    test_access! {


        pub(super) fn snapshot(&self) -> (AudioCheckpointStatus, usize, Option<RecordedMixerState>) {
            use AudioCheckpointStatus::*;
            let (outcome, _) = self.receipt.read();
            if outcome == AudioCommandDisposition::Queued {
                return (Pending, 0, None);
            }
            if outcome == AudioCommandDisposition::Discarded {
                return (Discarded, 0, None);
            }
            let state = self.state.load(Ordering::Acquire);
            let length = self.length.load(Ordering::Relaxed);
            let retained = length + self.retained_bytes.load(Ordering::Relaxed);
            if state != 1 {
                return (
                    if state == 3 {
                        CapacityExceeded
                    } else {
                        Unavailable
                    },
                    retained,
                    None,
                );
            }
            let bytes: Vec<_> = self.bytes[..length]
                .iter()
                .map(|byte| byte.load(Ordering::Relaxed))
                .collect();
            let compensation_length = self.compensation_length.load(Ordering::Relaxed);
            let analyzers_start = compensation_length + self.graphs_length.load(Ordering::Relaxed);
            let state_start = analyzers_start + self.analyzers_length.load(Ordering::Relaxed);
            match serde_json::from_slice::<RecordedMixerState>(&bytes[state_start..]) {
                Ok(mut saved) => {
                    if saved.compensation.is_some() != (compensation_length > 0) {
                        return (Unavailable, retained, None);
                    }
                    if let Some(history) = &mut saved.compensation {
                        history.extend_from_slice(&bytes[..compensation_length]);
                    }
                    if graphs::restore(&mut saved, &bytes[compensation_length..analyzers_start])
                        && analyzers::restore(&mut saved, &bytes[analyzers_start..state_start])
                        && self.samples.restore(&mut saved)
                        && self.groups.restore(&mut saved)
                        && self.transitions.restore(&mut saved)
                    {
                        (Ready, retained, Some(saved))
                    } else {
                        (Unavailable, retained, None)
                    }
                }
                Err(_) => (Unavailable, retained, None),
            }
        }
    }
}

struct BufferWriter<'a> {
    bytes: &'a [AtomicU8],
    length: usize,
}

impl Write for BufferWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let start = self.length.min(self.bytes.len());
        for (slot, byte) in self.bytes[start..].iter().zip(bytes) {
            slot.store(*byte, Ordering::Relaxed);
        }
        self.length = self.length.saturating_add(bytes.len());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
