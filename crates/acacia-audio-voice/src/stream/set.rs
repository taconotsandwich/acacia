use crate::stream::diagnostics::AudioDiagnosticsInternal;

use crate::voice::stream::StreamingVoiceProducerInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use acacia_audio_effects::cost::Stopwatch;

use crate::stream::diagnostics::AudioDiagnostics;

use crate::voice::stream::StreamingVoiceProducer;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioCodec, AudioError, AudioMemory, AudioMemoryCategory};

use super::refill::{DecodedStream, PreparedStreamPolicy};
use acacia_audio_codec::stream::io::IoCost;
use acacia_audio_codec::stream::io::IoMeasure;
use acacia_audio_codec::stream::source::StreamSource;

use super::storage::PreparedStreamRequest;

test_access! {

pub(crate) struct StreamCounter {
    value: AtomicUsize,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl StreamCounter {
    pub(super) fn with_storage(storage: acacia_audio_core::memory::MemoryReservation) -> Arc<Self> {
        Arc::new(Self {
            value: AtomicUsize::new(0),
            _storage: storage,
        })
    }
    test_access! {

        #[cfg(any(feature = "test-support", all(test, feature = "wav")))]
        pub(crate) fn new(memory: &acacia_audio_core::AudioMemory) -> Result<Arc<Self>, AudioError> {
            Ok(Self::with_storage(memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Streams,
                acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
            )?))
        }
    }
    test_access! {


        #[cfg(any(feature = "test-support", all(test, feature = "wav")))]
        pub(crate) fn load(&self, ordering: Ordering) -> usize {
            self.value.load(ordering)
        }
    }
}
test_access! {

pub(crate) struct StreamPermit(Arc<StreamCounter>);
}

impl StreamPermit {
    test_access! {
        pub(crate) fn acquire(count: &Arc<StreamCounter>, capacity: usize) -> Result<Self, AudioError> {
            count
                .value
                .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                    (count < capacity).then_some(count + 1)
                })
                .map_err(|_| AudioError::NoVoiceSlot)?;
            Ok(Self(Arc::clone(count)))
        }
    }
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        self.0.value.fetch_sub(1, Ordering::AcqRel);
    }
}
test_access! {

pub(crate) struct StreamRequest {
#[cfg(feature="test-support")]
    pub restart: Option<Arc<super::restart::RestartSignal>>,
#[cfg(not(feature="test-support"))]
    pub(crate) restart: Option<Arc<super::restart::RestartSignal>>,
#[cfg(feature="test-support")]
    pub buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
#[cfg(not(feature="test-support"))]
    pub(crate) buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
#[cfg(feature="test-support")]
    pub source: StreamSource,
#[cfg(not(feature="test-support"))]
    pub(crate) source: StreamSource,
#[cfg(feature="test-support")]
    pub codec: AudioCodec,
#[cfg(not(feature="test-support"))]
    pub(crate) codec: AudioCodec,
#[cfg(feature="test-support")]
    pub source_rate: u32,
#[cfg(not(feature="test-support"))]
    pub(crate) source_rate: u32,
#[cfg(feature="test-support")]
    pub start_frame: u64,
#[cfg(not(feature="test-support"))]
    pub(crate) start_frame: u64,
#[cfg(feature="test-support")]
    pub looping: bool,
#[cfg(not(feature="test-support"))]
    pub(crate) looping: bool,
#[cfg(feature="test-support")]
    pub loop_region: Option<std::ops::Range<u64>>,
#[cfg(not(feature="test-support"))]
    pub(crate) loop_region: Option<std::ops::Range<u64>>,
#[cfg(feature="test-support")]
    pub release: Option<StreamingVoiceProducer>,
#[cfg(not(feature="test-support"))]
    pub(crate) release: Option<StreamingVoiceProducer>,
#[cfg(feature="test-support")]
    pub producer: StreamingVoiceProducer,
#[cfg(not(feature="test-support"))]
    pub(crate) producer: StreamingVoiceProducer,
#[cfg(feature="test-support")]
    pub permit: StreamPermit,
#[cfg(not(feature="test-support"))]
    pub(crate) permit: StreamPermit,
}
}

struct OpenStream {
    decode_frames: usize,
    body: DecodedStream,
    release: Option<DecodedStream>,
    _permit: StreamPermit,
}

impl OpenStream {
    test_access! {
        fn open(request: PreparedStreamRequest, diagnostics: &AudioDiagnostics) -> Self {
            let PreparedStreamRequest {
                request,
                input,
                release_input,
                decoder,
                release_decoder,
            } = request;
            let release = request.release.map(|producer| {
                DecodedStream::open(
                    release_decoder.expect("prepared release decoder"),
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
                    release_input.expect("prepared release input"),
                    diagnostics,
                )
            });
            let restart = request.restart;
            let mut body = DecodedStream::open(
                decoder,
                request.source_rate,
                request.start_frame,
                request.looping,
                request.loop_region,
                request.producer,
                request.buffers,
                input,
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

    fn activity(&self) -> (u64, u64) {
        let (refills, decoded) = self.body.activity();
        let (tail_refills, tail_decoded) = self
            .release
            .as_ref()
            .map_or((0, 0), DecodedStream::activity);
        (
            refills.saturating_add(tail_refills),
            decoded.saturating_add(tail_decoded),
        )
    }
    test_access! {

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
}

type PreparedPolicies = (usize, PreparedStreamPolicy, Option<PreparedStreamPolicy>);

fn reserve_entries<T>(count: usize, memory: &AudioMemory) -> Result<MemoryReservation, AudioError> {
    let bytes = count
        .checked_mul(size_of::<T>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or(AudioError::InvalidParameter {
            name: "stream storage",
            reason: "capacity exceeds the addressable range",
        })?;
    memory.reserve(AudioMemoryCategory::Streams, bytes as u64)
}
test_access! {

pub(crate) struct StreamSet {
    refill_count: u64,
    decoded_frames: u64,
    pending_open_window: u64,
    pending_open_cost: Duration,
    pending_open_io: IoCost,
    slots: Box<[Option<OpenStream>]>,
    _slots_storage: MemoryReservation,
    memory: AudioMemory,
    next: usize,
    diagnostics: AudioDiagnostics,
}
}

impl StreamSet {
    test_access! {
        pub(crate) fn new(
            capacity: usize,
            diagnostics: AudioDiagnostics,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            let capacity = capacity.max(1);
            let storage = reserve_entries::<Option<OpenStream>>(capacity, memory)?;
            Ok(Self {
                refill_count: 0,
                decoded_frames: 0,
                pending_open_window: diagnostics.stream_window(),
                pending_open_cost: Duration::ZERO,
                pending_open_io: IoCost::default(),
                slots: (0..capacity).map(|_| None).collect(),
                _slots_storage: storage,
                memory: memory.clone(),
                next: 0,
                diagnostics,
            })
        }
    }

    test_access! {

        pub(crate) fn open(&mut self, request: PreparedStreamRequest) {
            let window = self.diagnostics.stream_window();
            self.advance_cost_window(window);
            let io = IoMeasure::start();
            let stopwatch = Stopwatch::start();
            if request.request.producer.consumer_released()
                && request
                    .request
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
    }

    pub(crate) fn configure_buffers(
        &mut self,
        buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions,
    ) -> Result<(), AudioError> {
        buffers.validate()?;
        // Prepare every allocation first. A failure leaves the entire running
        // set and the caller's configured policy untouched.
        let count = self
            .slots
            .iter()
            .flatten()
            .filter(|stream| !stream.released())
            .count();
        let _storage = reserve_entries::<PreparedPolicies>(count, &self.memory)?;
        let mut prepared = Vec::with_capacity(count);
        for (index, stream) in self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.as_ref()
                .filter(|stream| !stream.released())
                .map(|stream| (index, stream))
        }) {
            prepared.push((
                index,
                stream.body.prepare_policy(buffers)?,
                stream
                    .release
                    .as_ref()
                    .map(|release| release.prepare_policy(buffers))
                    .transpose()?,
            ));
        }
        for (index, body, release) in prepared {
            let stream = self.slots[index].as_mut().expect("prepared stream");
            stream.decode_frames = buffers.decode_frames as usize;
            stream.body.apply_policy(body);
            if let (Some(stream), Some(policy)) = (&mut stream.release, release) {
                stream.apply_policy(policy);
            }
        }
        self.publish_buffer_status();
        Ok(())
    }

    fn publish_buffer_status(&self) {
        let mut status = acacia_audio_codec::stream::buffers::StreamBufferStatus {
            refill_count: self.refill_count,
            decoded_frames: self.decoded_frames,
            ..Default::default()
        };
        for stream in self.slots.iter().flatten() {
            stream.body.add_buffer_status(&mut status);
            if let Some(release) = &stream.release {
                release.add_buffer_status(&mut status);
            }
        }
        self.diagnostics.record_stream_buffers(status);
    }

    fn advance_cost_window(&mut self, window: u64) {
        if self.pending_open_window != window {
            self.pending_open_cost = Duration::ZERO;
            self.pending_open_io.elapsed = Duration::ZERO;
            self.pending_open_window = window;
        }
    }
    test_access! {

        pub(crate) fn pump(&mut self, budget_frames: usize, manual: bool) -> usize {
            self.pump_with_clock(budget_frames, manual, Stopwatch::start, |timer| timer.elapsed())
        }
    }

    fn pump_with_clock<T>(
        &mut self,
        mut budget_frames: usize,
        manual: bool,
        start: impl FnOnce() -> T,
        elapsed: impl FnOnce(T) -> Duration,
    ) -> usize {
        let window = self.diagnostics.stream_window();
        self.advance_cost_window(window);
        let io = IoMeasure::start();
        let stopwatch = start();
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
                let before = stream.activity();
                match stream.pump(budget_frames.min(stream.decode_frames), manual) {
                    Ok(decoded) => budget_frames -= decoded,
                    Err(_) => {
                        self.diagnostics.reject_voice();
                        stream.finish();
                    }
                }
                let after = stream.activity();
                self.refill_count = self
                    .refill_count
                    .saturating_add(after.0.saturating_sub(before.0));
                self.decoded_frames = self
                    .decoded_frames
                    .saturating_add(after.1.saturating_sub(before.1));
            }
        }
        self.next = (self.next + 1) % self.slots.len();
        self.publish_buffer_status();
        if had_work {
            let opening = std::mem::take(&mut self.pending_open_cost);
            let elapsed = opening.saturating_add(elapsed(stopwatch));
            let mut measured = std::mem::take(&mut self.pending_open_io);
            measured.add(io.finish());
            self.diagnostics
                .record_stream_cost(window, elapsed, measured);
        }
        initial_budget - budget_frames
    }

    test_access! {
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
    }

    pub(crate) fn clear(&mut self) {
        for slot in &mut self.slots {
            if let Some(mut stream) = slot.take() {
                stream.finish();
            }
        }
        self.publish_buffer_status();
    }

    test_access! {
        #[cfg(any(feature = "test-support", all(test, feature = "wav")))]
        pub(crate) fn is_empty(&self) -> bool {
            self.slots.iter().all(Option::is_none)
        }
    }
}

#[cfg(all(test, feature = "wav"))]
#[path = "../tests/stream/set.rs"]
mod tests;
