use super::analyzers::RecordedAnalyzerObservation;
use super::stream::event::{Header, RecordedStreamEvent, RecordedStreamObservation};
use crate::command_capture::timeline::Timeline;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

const HEADER_WORDS: usize = 20;

#[derive(Debug)]
pub(crate) struct InputCaptureBuffer {
    words: Box<[AtomicU32]>,
    claimed: AtomicUsize,
    missed: AtomicUsize,
    timeline: Arc<Timeline>,
}

pub(super) struct InputSnapshot {
    pub(super) streams: Vec<RecordedStreamObservation>,
    pub(super) analyzers: Vec<RecordedAnalyzerObservation>,
    pub(super) bytes: usize,
    pub(super) missed: usize,
    pub(super) pending: bool,
}

impl InputCaptureBuffer {
    pub(in crate::command_capture) fn new(bytes: usize, timeline: Arc<Timeline>) -> Self {
        Self {
            words: (0..bytes / size_of::<u32>())
                .map(|_| AtomicU32::new(0))
                .collect(),
            claimed: AtomicUsize::new(0),
            missed: AtomicUsize::new(0),
            timeline,
        }
    }

    pub(super) fn record_stream(&self, stream: u64, event: RecordedStreamEvent<&[f32]>) {
        let pcm = match &event {
            RecordedStreamEvent::Pull { pcm_bits, .. } => *pcm_bits,
            _ => &[],
        };
        self.record(
            stream,
            event.header(),
            pcm,
            matches!(event, RecordedStreamEvent::Claim { .. }),
        );
    }

    pub(super) fn record_analyzer(&self, observation: RecordedAnalyzerObservation) {
        self.record(
            observation.analyzer,
            Header {
                kind: 7,
                values: [
                    observation.samples as u64,
                    observation.channels as u64,
                    u64::from(observation.sample_rate),
                    observation.dsp_sample,
                    u64::from(observation.reset),
                    0,
                    0,
                    0,
                ],
            },
            &[],
            false,
        );
    }

    fn record(&self, id: u64, header: Header, pcm: &[f32], settle: bool) {
        if !settle && !self.timeline.active() && !self.timeline.has_inflight() {
            return;
        }
        let words = HEADER_WORDS.saturating_add(pcm.len());
        let Ok(start) = self
            .claimed
            .try_update(Ordering::AcqRel, Ordering::Acquire, |start| {
                start
                    .checked_add(words)
                    .filter(|end| *end <= self.words.len())
            })
        else {
            self.missed.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let slots = &self.words[start..start + words];
        slots[1].store(header.kind, Ordering::Relaxed);
        slots[2].store(id as u32, Ordering::Relaxed);
        slots[3].store((id >> 32) as u32, Ordering::Relaxed);
        let (pairs, _) = slots[4..HEADER_WORDS].as_chunks::<2>();
        for (pair, value) in pairs.iter().zip(header.values) {
            pair[0].store(value as u32, Ordering::Relaxed);
            pair[1].store((value >> 32) as u32, Ordering::Relaxed);
        }
        for (slot, sample) in slots[HEADER_WORDS..].iter().zip(pcm) {
            slot.store(sample.to_bits(), Ordering::Relaxed);
        }
        slots[0].store(words as u32, Ordering::Release);
    }

    pub(in crate::command_capture) fn snapshot(&self) -> InputSnapshot {
        let claimed = self.claimed.load(Ordering::Acquire);
        let mut cursor = 0;
        let mut observations = Vec::new();
        let mut analyzers = Vec::new();
        while cursor < claimed {
            let count = self.words[cursor].load(Ordering::Acquire) as usize;
            if count == 0 {
                break;
            }
            let slots = &self.words[cursor..cursor + count];
            let read_pair = |pair: &[AtomicU32]| {
                u64::from(pair[0].load(Ordering::Relaxed))
                    | (u64::from(pair[1].load(Ordering::Relaxed)) << 32)
            };
            let header = Header {
                kind: slots[1].load(Ordering::Relaxed),
                values: std::array::from_fn(|index| read_pair(&slots[4 + index * 2..])),
            };
            if header.kind == 7 {
                let values = header.values;
                analyzers.push(RecordedAnalyzerObservation {
                    analyzer: read_pair(&slots[2..]),
                    samples: values[0] as usize,
                    channels: values[1] as usize,
                    sample_rate: values[2] as u32,
                    dsp_sample: values[3],
                    reset: values[4] != 0,
                });
            } else {
                observations.push(RecordedStreamObservation {
                    stream: read_pair(&slots[2..]),
                    event: RecordedStreamEvent::from_header(
                        header,
                        slots[HEADER_WORDS..]
                            .iter()
                            .map(|slot| slot.load(Ordering::Relaxed))
                            .collect(),
                    ),
                });
            }
            cursor += count;
        }
        InputSnapshot {
            streams: observations,
            analyzers,
            bytes: claimed * size_of::<u32>(),
            missed: self.missed.load(Ordering::Acquire),
            pending: cursor != claimed,
        }
    }
}
