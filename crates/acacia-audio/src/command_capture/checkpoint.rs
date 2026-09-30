use super::{AudioCommandDisposition, RecordedMixerState, receipt::Receipt};
use crate::mixer::MixerEngine;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicUsize, Ordering},
    },
};

mod samples;
mod streams;
pub(crate) use samples::Samples;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCheckpointStatus {
    #[default]
    Pending,
    Ready,
    Unavailable,
    CapacityExceeded,
    Discarded,
}

#[derive(Debug)]
pub(crate) struct Checkpoint {
    bytes: Box<[AtomicU8]>,
    length: AtomicUsize,
    sample_bytes: AtomicUsize,
    samples: Samples,
    streams: streams::Streams,
    state: AtomicU8,
    pub(crate) receipt: Arc<Receipt>,
}

impl Checkpoint {
    pub(super) fn new(
        capacity: usize,
        inputs: Arc<super::observations::InputCaptureBuffer>,
    ) -> Self {
        Self {
            bytes: (0..capacity).map(|_| AtomicU8::new(0)).collect(),
            length: AtomicUsize::new(0),
            sample_bytes: AtomicUsize::new(0),
            samples: Samples::new(),
            streams: streams::Streams::new(inputs),
            state: AtomicU8::new(0),
            receipt: Arc::default(),
        }
    }

    pub(crate) fn capture(&self, mixer: &mut MixerEngine) {
        let sample_bytes = Samples::bytes(mixer).unwrap_or(usize::MAX);
        if sample_bytes > self.bytes.len() {
            self.sample_bytes.store(self.bytes.len(), Ordering::Relaxed);
            self.state.store(3, Ordering::Release);
            return;
        }
        self.sample_bytes.store(sample_bytes, Ordering::Relaxed);
        if !self.streams.attach(mixer) {
            self.state.store(2, Ordering::Release);
            return;
        }
        let available = self.bytes.len() - sample_bytes;
        let mut writer = BufferWriter {
            bytes: &self.bytes[..available],
            length: 0,
        };
        let supported = mixer.write_checkpoint(&mut writer, &self.samples);
        let state = if !supported {
            2
        } else if writer.length > available {
            3
        } else {
            1
        };
        self.length
            .store(writer.length.min(available), Ordering::Relaxed);
        self.state.store(state, Ordering::Release);
    }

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
        let retained = length + self.sample_bytes.load(Ordering::Relaxed);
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
        match serde_json::from_slice(&bytes) {
            Ok(mut saved) => {
                if self.samples.restore(&mut saved) {
                    (Ready, retained, Some(saved))
                } else {
                    (Unavailable, retained, None)
                }
            }
            Err(_) => (Unavailable, retained, None),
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
