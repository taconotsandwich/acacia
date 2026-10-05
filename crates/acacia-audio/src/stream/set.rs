use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::mixer::cost::Stopwatch;
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::voice::stream::StreamingVoiceProducer;
use crate::{AudioCodec, AudioError};

use super::io::{IoCost, IoMeasure};
use super::refill::DecodedStream;
use super::source::StreamSource;

pub(crate) struct StreamPermit(Arc<AtomicUsize>);

impl StreamPermit {
    pub(crate) fn acquire(count: &Arc<AtomicUsize>, capacity: usize) -> Result<Self, AudioError> {
        count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < capacity).then_some(count + 1)
            })
            .map_err(|_| AudioError::NoVoiceSlot)?;
        Ok(Self(Arc::clone(count)))
    }
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) struct StreamRequest {
    pub(crate) restart: Option<Arc<super::restart::RestartSignal>>,
    pub(crate) buffers: crate::StreamBufferOptions,
    pub(crate) source: StreamSource,
    pub(crate) codec: AudioCodec,
    pub(crate) source_rate: u32,
    pub(crate) start_frame: u64,
    pub(crate) looping: bool,
    pub(crate) loop_region: Option<std::ops::Range<u64>>,
    pub(crate) release: Option<StreamingVoiceProducer>,
    pub(crate) producer: StreamingVoiceProducer,
    pub(crate) permit: StreamPermit,
}

struct OpenStream {
    decode_frames: usize,
    body: DecodedStream,
    release: Option<DecodedStream>,
    _permit: StreamPermit,
}

impl OpenStream {
    fn open(request: StreamRequest, diagnostics: &AudioDiagnostics) -> Self {
        let release = request.release.map(|producer| {
            DecodedStream::open(
                request.source.clone(),
                request.codec,
                request.source_rate,
                request
                    .loop_region
                    .as_ref()
                    .expect("outro has a loop region")
                    .end,
                false,
                None,
                producer,
                request.buffers,
                diagnostics,
            )
        });
        let restart = request.restart;
        let mut body = DecodedStream::open(
            request.source,
            request.codec,
            request.source_rate,
            request.start_frame,
            request.looping,
            request.loop_region,
            request.producer,
            request.buffers,
            diagnostics,
        );
        body.set_restart(restart, request.start_frame);
        Self {
            decode_frames: request.buffers.decode_frames as usize,
            body,
            release,
            _permit: request.permit,
        }
    }

    fn released(&self) -> bool {
        self.body.released() && self.release.as_ref().is_none_or(DecodedStream::released)
    }

    fn finish(&mut self) {
        self.body.finish();
        if let Some(release) = &mut self.release {
            release.finish();
        }
    }

    fn pump(&mut self, budget: usize, manual: bool) -> Result<usize, AudioError> {
        if let Some(release) = &mut self.release
            && !release.ready()
        {
            return release.pump(budget, manual);
        }
        let decoded = self.body.pump(budget, manual)?;
        let tail = if let Some(release) = &mut self.release {
            release.pump(budget.saturating_sub(decoded), manual)?
        } else {
            0
        };
        Ok(decoded + tail)
    }
}

pub(crate) struct StreamSet {
    pending_open_window: u64,
    pending_open_cost: Duration,
    pending_open_io: IoCost,
    slots: Box<[Option<OpenStream>]>,
    next: usize,
    diagnostics: AudioDiagnostics,
}

impl StreamSet {
    pub(crate) fn new(capacity: usize, diagnostics: AudioDiagnostics) -> Self {
        Self {
            pending_open_window: diagnostics.stream_window(),
            pending_open_cost: Duration::ZERO,
            pending_open_io: IoCost::default(),
            slots: (0..capacity.max(1)).map(|_| None).collect(),
            next: 0,
            diagnostics,
        }
    }

    pub(crate) fn open(&mut self, request: StreamRequest) {
        let window = self.diagnostics.stream_window();
        self.advance_cost_window(window);
        let io = IoMeasure::start();
        let stopwatch = Stopwatch::start();
        if request.producer.consumer_released()
            && request
                .release
                .as_ref()
                .is_none_or(StreamingVoiceProducer::consumer_released)
        {
            return;
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .expect("a stream permit reserves a slot before enqueueing");
        *slot = Some(OpenStream::open(request, &self.diagnostics));
        self.pending_open_cost = self.pending_open_cost.saturating_add(stopwatch.elapsed());
        self.pending_open_io.add(io.finish());
    }

    fn advance_cost_window(&mut self, window: u64) {
        if self.pending_open_window != window {
            self.pending_open_cost = Duration::ZERO;
            self.pending_open_io.elapsed = Duration::ZERO;
            self.pending_open_window = window;
        }
    }

    pub(crate) fn pump(&mut self, mut budget_frames: usize, manual: bool) -> usize {
        let window = self.diagnostics.stream_window();
        self.advance_cost_window(window);
        let io = IoMeasure::start();
        let stopwatch = Stopwatch::start();
        let had_work = !self.pending_open_cost.is_zero()
            || self.pending_open_io.calls != 0
            || self.slots.iter().any(Option::is_some);
        let initial_budget = budget_frames;
        for offset in 0..self.slots.len() {
            let index = (self.next + offset) % self.slots.len();
            let Some(stream) = &mut self.slots[index] else {
                continue;
            };
            if stream.released() {
                self.slots[index] = None;
                continue;
            }
            if budget_frames > 0 {
                match stream.pump(budget_frames.min(stream.decode_frames), manual) {
                    Ok(decoded) => budget_frames -= decoded,
                    Err(_) => {
                        self.diagnostics.reject_voice();
                        stream.finish();
                    }
                }
            }
        }
        self.next = (self.next + 1) % self.slots.len();
        if had_work {
            let opening = std::mem::take(&mut self.pending_open_cost);
            let elapsed = opening.saturating_add(stopwatch.elapsed());
            let mut measured = std::mem::take(&mut self.pending_open_io);
            measured.add(io.finish());
            self.diagnostics
                .record_stream_cost(window, elapsed, measured);
        }
        initial_budget - budget_frames
    }

    /// Give each open stream one configured decode quantum, rotating the first
    /// stream each round. Replacement streams also receive their own budget.
    pub(crate) fn pump_round(&mut self, manual: bool) -> usize {
        let budget = self
            .slots
            .iter()
            .flatten()
            .map(|stream| stream.decode_frames)
            .sum();
        self.pump(budget, manual)
    }

    pub(crate) fn clear(&mut self) {
        for slot in &mut self.slots {
            if let Some(mut stream) = slot.take() {
                stream.finish();
            }
        }
    }

    #[cfg(all(test, feature = "wav"))]
    pub(crate) fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }
}

#[cfg(all(test, feature = "wav"))]
#[path = "../tests/stream/set.rs"]
mod tests;
