use super::event::{Header, RecordedStreamEvent, RecordedStreamObservation};
use crate::command_capture::timeline::Timeline;
use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicUsize, Ordering},
};

const HEADER_WORDS: usize = 20;

#[derive(Debug)]
pub(crate) struct StreamCaptureBuffer {
    words: Box<[AtomicU32]>,
    claimed: AtomicUsize,
    missed: AtomicUsize,
    timeline: Arc<Timeline>,
}

impl StreamCaptureBuffer {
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

    pub(super) fn record(&self, stream: u64, event: RecordedStreamEvent<&[f32]>) {
        if !matches!(event, RecordedStreamEvent::Claim { .. })
            && !self.timeline.active()
            && !self.timeline.has_inflight()
        {
            return;
        }
        let pcm = match &event {
            RecordedStreamEvent::Pull { pcm_bits, .. } => *pcm_bits,
            _ => &[],
        };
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
        let header = event.header();
        let slots = &self.words[start..start + words];
        slots[1].store(header.kind, Ordering::Relaxed);
        slots[2].store(stream as u32, Ordering::Relaxed);
        slots[3].store((stream >> 32) as u32, Ordering::Relaxed);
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

    pub(in crate::command_capture) fn snapshot(
        &self,
    ) -> (Vec<RecordedStreamObservation>, usize, usize, bool) {
        let claimed = self.claimed.load(Ordering::Acquire);
        let mut cursor = 0;
        let mut observations = Vec::new();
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
            cursor += count;
        }
        (
            observations,
            claimed * size_of::<u32>(),
            self.missed.load(Ordering::Acquire),
            cursor != claimed,
        )
    }
}
