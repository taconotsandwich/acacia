use crate::input::drift::{
    AudioInputDriftOptions, AudioInputDriftStatus, DriftController, DriftMeter,
};
use crate::transport::Mailbox;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// The fixed buffering budget for a streaming voice.
///
/// At Opus's 48 kHz sample rate, `48_000 frames/s * 120 ms / 1_000 = 5_760`
/// frames, enough to hold one maximum-duration Opus packet per channel.
pub const STREAMING_VOICE_LATENCY_MS: u32 = 120;

const CONTROL_ACTIVE: u64 = 1 << 63;
const CONTROL_FLUSHING: u64 = 1 << 62;
const CONTROL_FLAGS: u64 = CONTROL_ACTIVE | CONTROL_FLUSHING;
const GENERATION_MASK: u64 = !CONTROL_FLAGS;
const INITIAL_GENERATION: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StreamingVoiceCursor {
    pub generation: u64,
    pub consumed_frames: u64,
}

#[cfg(feature = "test-support")]
pub mod buffer;
#[cfg(not(feature = "test-support"))]
mod buffer;
#[cfg(feature = "test-support")]
pub mod resize;
#[cfg(not(feature = "test-support"))]
pub(crate) mod resize;
pub use buffer::streaming_voice_with_drift;
pub use buffer::{streaming_voice, streaming_voice_with_latency};

pub(crate) use buffer::streaming_voice_with_capacity;

struct StreamingVoiceRing {
    drift: Option<DriftMeter>,
    /// Replacement PCM storage the claimed source adopts at its next read,
    /// and the storage it replaced, returned so that the producer thread
    /// frees it. At most one replacement is in flight.
    pending_buffer: Mailbox<Arc<buffer::StreamBuffer>>,
    retired_buffer: Mailbox<Arc<buffer::StreamBuffer>>,
    /// The stream budget charge for the decoded scratch that the consumer and
    /// then its claimed source carry. Each holds this ring, so the charge lasts
    /// as long as the scratch.
    _decoded_reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    /// The capacity of the most recently published storage.
    capacity_frames: AtomicUsize,
    sample_rate: u32,
    channels: u16,
    /// Frame positions count every frame the stream has carried. They are u64
    /// on every target, so a 32-bit `usize` cannot wrap them mid-stream and
    /// move the slot a position maps to.
    read_position: AtomicU64,
    write_position: AtomicU64,
    flush_position: AtomicU64,
    control: AtomicU64,
    ended_generation: AtomicU64,
    consumer_ended_generation: AtomicU64,
    consumed_frames: AtomicU64,
    playback: playback::PlaybackCursor,
    deferred_playback: AtomicBool,
    pending_playback: AtomicUsize,
    underrun_frames: AtomicU64,
    consumer_claimed: AtomicBool,
    consumer_active: AtomicBool,
    primed: Arc<AtomicBool>,
}

impl StreamingVoiceRing {
    fn buffered_frames(&self) -> usize {
        // Loading the read cursor first makes a concurrent read only age this
        // snapshot; it cannot combine a newer read with an older write.
        let read_position = self.read_position.load(Ordering::Acquire);
        let write_position = self.write_position.load(Ordering::Acquire);
        // Capped at the newest capacity so a stale pair never reports more
        // than the ring holds. The cap is a `usize`, so the count fits one.
        write_position
            .wrapping_sub(read_position)
            .min(self.capacity_frames.load(Ordering::Acquire) as u64) as usize
    }

    fn cursor(&self) -> Option<StreamingVoiceCursor> {
        let control_before = self.control.load(Ordering::Acquire);
        if control_before & CONTROL_FLAGS != 0 {
            return None;
        }
        let consumed_frames = if self.deferred_playback.load(Ordering::Acquire) {
            let cursor = self.playback.read()?;
            if cursor.generation == control_before & GENERATION_MASK {
                cursor.consumed_frames
            } else {
                0
            }
        } else {
            self.consumed_frames.load(Ordering::Acquire)
        };
        let control_after = self.control.load(Ordering::Acquire);
        if control_before != control_after || control_after & CONTROL_FLAGS != 0 {
            return None;
        }
        Some(StreamingVoiceCursor {
            generation: control_after & GENERATION_MASK,
            consumed_frames,
        })
    }
}

pub struct StreamingVoiceProducer {
    memory: Option<acacia_audio_core::AudioMemory>,
    ring: Arc<StreamingVoiceRing>,
    buffer: Arc<buffer::StreamBuffer>,
    resize_pending: bool,
    prebuffer_percent: u32,
    write_position: u64,
    generation: u64,
    finished: bool,
}

impl StreamingVoiceProducer {
    test_access! {
        pub(crate) fn memory(&self) -> Option<&acacia_audio_core::AudioMemory> {
            self.memory.as_ref()
        }
    }

    pub(crate) fn drift_status(&self) -> Option<AudioInputDriftStatus> {
        self.ring.drift.as_ref().map(DriftMeter::read)
    }
    test_access! {

        pub(crate) fn prime(&self) {
            self.ring.primed.store(true, Ordering::Release);
        }
    }

    /// Writes as many complete interleaved frames as the current ring can hold.
    /// The return value is a frame count; an incomplete trailing frame is not
    /// written.
    pub fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        self.reclaim_buffer();
        if self.finished {
            return 0;
        }

        let channels = usize::from(self.ring.channels);
        let input_frames = samples.len() / channels;
        let read_position = self.ring.read_position.load(Ordering::Acquire);
        let buffered_frames = self
            .buffer
            .queued_frames(read_position, self.write_position);
        let writable_frames = self.buffer.capacity_frames - buffered_frames;
        let frames_to_write = input_frames.min(writable_frames);

        for frame in 0..frames_to_write {
            let ring_start = self
                .buffer
                .slot_start(self.write_position.wrapping_add(frame as u64));
            let input_start = frame * channels;
            for channel in 0..channels {
                // This frame is outside the consumer's published read range;
                // the Release store of write_position publishes it.
                self.buffer.slots[ring_start + channel]
                    .store(samples[input_start + channel].to_bits(), Ordering::Relaxed);
            }
        }

        self.write_position = self.write_position.wrapping_add(frames_to_write as u64);
        self.ring
            .write_position
            .store(self.write_position, Ordering::Release);
        self.buffer
            .write_position
            .store(self.write_position, Ordering::Release);
        if self.buffered_frames() >= self.prebuffer_frames() {
            self.prime();
        }
        frames_to_write
    }

    /// Discards every queued frame and starts a new stream generation.
    ///
    /// The producer may briefly spin here while an in-progress audio-thread
    /// bulk read notices the flush. The audio thread never spins or waits.
    pub fn flush(&mut self) -> u64 {
        self.flush_after_publish(|| {})
    }
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn flush_with_test_hook(&mut self, published: impl FnOnce()) -> u64 {
            self.flush_after_publish(published)
        }
    }

    fn flush_after_publish(&mut self, published: impl FnOnce()) -> u64 {
        self.reclaim_buffer();
        let next_generation = next_generation(self.generation);

        loop {
            let control = self.ring.control.load(Ordering::Acquire);
            let desired = next_generation | CONTROL_FLUSHING | (control & CONTROL_ACTIVE);
            if self
                .ring
                .control
                .compare_exchange(control, desired, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                break;
            }
        }
        published();

        while self.ring.control.load(Ordering::Acquire) & CONTROL_ACTIVE != 0 {
            std::hint::spin_loop();
        }

        let flush_position = self.write_position;
        self.ring
            .read_position
            .store(flush_position, Ordering::Release);
        self.ring
            .flush_position
            .store(flush_position, Ordering::Relaxed);
        self.ring.ended_generation.store(0, Ordering::Relaxed);
        self.ring.consumed_frames.store(0, Ordering::Relaxed);
        self.finished = false;
        self.generation = next_generation;
        self.ring.control.store(next_generation, Ordering::Release);
        next_generation
    }

    /// Marks the current generation as complete after its queued frames drain.
    pub fn finish(&mut self) {
        self.reclaim_buffer();
        self.finished = true;
        self.ring
            .ended_generation
            .store(self.generation, Ordering::Release);
        self.prime();
    }

    /// Returns cumulative missing source frames that the consumer replaced
    /// with silence. Multichannel frames count once; flushes and end-of-stream
    /// tails are not underruns.
    pub fn underrun_frames(&self) -> u64 {
        self.ring.underrun_frames.load(Ordering::Acquire)
    }

    /// Returns a snapshot of complete frames currently queued in the ring.
    pub fn buffered_frames(&self) -> usize {
        self.ring.buffered_frames()
    }

    /// Returns a snapshot of complete frames the ring can currently accept.
    pub fn writable_frames(&self) -> usize {
        self.buffer
            .capacity_frames
            .saturating_sub(self.buffered_frames())
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn cursor(&self) -> Option<StreamingVoiceCursor> {
        self.ring.cursor()
    }

    pub fn capacity_frames(&self) -> usize {
        self.buffer.capacity_frames
    }

    pub fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.ring.channels
    }
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn allocated_sample_bytes(&self) -> usize {
            std::mem::size_of_val(&*self.buffer.slots)
        }
    }

    test_access! {

        /// Starts this empty, unclaimed ring at `position` instead of 0, as if
        /// that many frames had already streamed through it.
        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn seed_position(&mut self, position: u64) {
            assert_eq!(self.buffered_frames(), 0, "only an empty ring is seeded");
            assert!(
                !self.ring.consumer_claimed.load(Ordering::Acquire),
                "the ring is seeded before its consumer is claimed"
            );
            self.write_position = position;
            self.ring.read_position.store(position, Ordering::Relaxed);
            self.ring.flush_position.store(position, Ordering::Relaxed);
            self.ring.write_position.store(position, Ordering::Release);
            self.buffer
                .write_position
                .store(position, Ordering::Release);
        }
    }
}

impl fmt::Debug for StreamingVoiceProducer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceProducer")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field("capacity_frames", &self.buffer.capacity_frames)
            .field("generation", &self.generation)
            .field("finished", &self.finished)
            .finish()
    }
}

pub struct StreamingVoiceConsumer {
    decoder: Option<manual::DecoderRefill>,
    trace: Option<crate::command_capture::stream::StreamTrace>,
    drift: Option<Box<DriftController>>,
    ring: Arc<StreamingVoiceRing>,
    delivery: Option<crate::voice::monitor::delivery::DeliveryQueue>,
    /// The claimed source's resample input, allocated with the ring so that
    /// claiming on the audio thread never allocates.
    decoded: Box<[f32]>,
    /// The ring's first PCM storage, handed to the claimed source.
    #[allow(
        clippy::redundant_allocation,
        reason = "The source swaps whole mailbox envelopes, never allocating on the audio thread."
    )]
    buffer: Box<Arc<buffer::StreamBuffer>>,
}

impl StreamingVoiceConsumer {
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn allocated_sample_bytes(&self) -> usize {
            std::mem::size_of_val(&*self.decoded)
        }
    }

    /// Turns the one-shot token into the ring's source. Each ring has exactly
    /// one consumer and claiming consumes it, so a claim always succeeds.
    fn claim_unrecorded(self) -> StreamingVoiceSource {
        let Self {
            decoder,
            trace,
            drift,
            ring,
            delivery,
            decoded,
            buffer,
        } = self;
        ring.consumer_active.store(true, Ordering::Release);
        ring.consumer_claimed.store(true, Ordering::Release);

        let control = ring.control.load(Ordering::Acquire);
        let (generation, read_position) = if control & CONTROL_FLAGS == 0 {
            (
                control & GENERATION_MASK,
                ring.read_position.load(Ordering::Acquire),
            )
        } else {
            // A token claimed during a flush must synchronize to the final
            // flush position after the producer publishes the stable control.
            (0, 0)
        };
        StreamingVoiceSource {
            buffer,
            decoder,
            trace,
            read_started: false,
            restart: None,
            ring,
            delivery,
            read_position,
            generation,
            decoded,
            drift,
            decoded_frames: 0,
            input_ended: false,
            underrun_phase: 0.0,
        }
    }
}

impl fmt::Debug for StreamingVoiceConsumer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceConsumer")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field(
                "capacity_frames",
                &self.ring.capacity_frames.load(Ordering::Acquire),
            )
            .finish_non_exhaustive()
    }
}

pub struct StreamingVoiceSource {
    #[allow(
        clippy::redundant_allocation,
        reason = "The mailbox envelope must survive until off-thread reclamation."
    )]
    buffer: Box<Arc<buffer::StreamBuffer>>,
    decoder: Option<manual::DecoderRefill>,
    trace: Option<crate::command_capture::stream::StreamTrace>,
    read_started: bool,
    restart: Option<Box<restart::RestartReader>>,
    drift: Option<Box<DriftController>>,
    ring: Arc<StreamingVoiceRing>,
    delivery: Option<crate::voice::monitor::delivery::DeliveryQueue>,
    read_position: u64,
    generation: u64,
    decoded: Box<[f32]>,
    decoded_frames: usize,
    input_ended: bool,
    underrun_phase: f64,
}

impl StreamingVoiceSource {
    test_access! {
        pub(crate) fn underrun_frames(&self) -> u64 {
            self.ring.underrun_frames.load(Ordering::Acquire)
        }
    }
}

#[cfg(feature = "test-support")]
pub mod monitor;
#[cfg(not(feature = "test-support"))]
mod monitor;
#[cfg(feature = "test-support")]
pub mod playback;
#[cfg(not(feature = "test-support"))]
pub(crate) mod playback;
pub(crate) use playback::StreamPlaybackRoute;
#[cfg(feature = "test-support")]
pub mod manual;
#[cfg(not(feature = "test-support"))]
pub(crate) mod manual;
#[cfg(feature = "test-support")]
pub mod read;
#[cfg(not(feature = "test-support"))]
mod read;
#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
mod recording;
#[cfg(feature = "test-support")]
pub mod restart;
#[cfg(not(feature = "test-support"))]
mod restart;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
pub(crate) mod snapshot;

pub use monitor::StreamingVoiceMonitor;

impl fmt::Debug for StreamingVoiceSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceSource")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field(
                "capacity_frames",
                &self.ring.capacity_frames.load(Ordering::Acquire),
            )
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl Drop for StreamingVoiceSource {
    fn drop(&mut self) {
        self.ring.consumer_active.store(false, Ordering::Release);
    }
}
test_access! {

pub(crate) struct StreamingRead {
#[cfg(feature="test-support")]
    pub frames_read: usize,
#[cfg(not(feature="test-support"))]
    pub(crate) frames_read: usize,
#[cfg(feature="test-support")]
    pub status: StreamingReadStatus,
#[cfg(not(feature="test-support"))]
    pub(crate) status: StreamingReadStatus,
#[cfg(feature="test-support")]
    pub generation_changed: bool,
#[cfg(not(feature="test-support"))]
    pub(crate) generation_changed: bool,
}
}

impl StreamingRead {
    fn flushed(generation_changed: bool) -> Self {
        Self {
            frames_read: 0,
            status: StreamingReadStatus::Flushed,
            generation_changed,
        }
    }
}
test_access! {

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamingReadStatus {
    Running,
    Flushed,
    Ended,
}
}

struct ActiveRead<'a> {
    control: &'a AtomicU64,
    active: bool,
}

impl<'a> ActiveRead<'a> {
    fn new(control: &'a AtomicU64) -> Self {
        Self {
            control,
            active: true,
        }
    }

    fn finish(mut self) -> u64 {
        self.active = false;
        self.control.fetch_and(!CONTROL_ACTIVE, Ordering::AcqRel)
    }
}

impl Drop for ActiveRead<'_> {
    fn drop(&mut self) {
        if self.active {
            self.control.fetch_and(!CONTROL_ACTIVE, Ordering::Release);
        }
    }
}

fn next_generation(generation: u64) -> u64 {
    if generation >= GENERATION_MASK {
        INITIAL_GENERATION
    } else {
        generation + 1
    }
}

fn allocate<T>(len: usize, value: impl FnMut() -> T) -> Option<Box<[T]>> {
    let mut slots = Vec::new();
    slots.try_reserve_exact(len).ok()?;
    slots.resize_with(len, value);
    Some(slots.into_boxed_slice())
}

pub trait StreamingVoiceProducerInternal: Sized {
    fn consumer_released(&self) -> bool;
}

impl StreamingVoiceProducerInternal for StreamingVoiceProducer {
    fn consumer_released(&self) -> bool {
        !self.ring.consumer_active.load(Ordering::Acquire) && Arc::strong_count(&self.ring) == 1
    }
}

pub trait StreamingVoiceConsumerInternal: Sized {
    fn priming_signal(&self) -> manual::PrimingSignal;
}

impl StreamingVoiceConsumerInternal for StreamingVoiceConsumer {
    fn priming_signal(&self) -> manual::PrimingSignal {
        manual::PrimingSignal::new(Arc::clone(&self.ring.primed), self.decoder.clone())
    }
}
