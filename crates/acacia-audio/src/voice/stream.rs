use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamingVoiceCursor {
    pub generation: u64,
    pub consumed_frames: u64,
}

/// Creates the producer and one-shot consumer token for a streaming voice.
///
/// This allocation and all producer methods (`write_interleaved`, `flush`,
/// and `finish`) run off the audio thread. Claiming the token and pulling from
/// the claimed source run on the audio thread; those operations only touch the
/// fixed allocation and atomics, never allocate, lock, wait, or make syscalls.
/// The off-thread owner keeps the producer alive until the voice has finished,
/// so that owner also performs the allocation's final reclamation.
pub fn streaming_voice(
    sample_rate: u32,
    channels: u16,
) -> Option<(StreamingVoiceProducer, StreamingVoiceConsumer)> {
    let (producer, consumer) =
        streaming_voice_with_latency(sample_rate, channels, STREAMING_VOICE_LATENCY_MS)?;
    producer.prime();
    Some((producer, consumer))
}

pub fn streaming_voice_with_latency(
    sample_rate: u32,
    channels: u16,
    latency_ms: u32,
) -> Option<(StreamingVoiceProducer, StreamingVoiceConsumer)> {
    if sample_rate == 0 || channels == 0 || latency_ms == 0 {
        return None;
    }

    let capacity_frames_u64 = u64::from(sample_rate)
        .checked_mul(u64::from(latency_ms))?
        .checked_add(999)?
        / 1_000;
    let capacity_frames = usize::try_from(capacity_frames_u64.max(1)).ok()?;
    let capacity_samples = capacity_frames.checked_mul(usize::from(channels))?;

    let slots = allocate(capacity_samples, || AtomicU32::new(0.0f32.to_bits()))?;
    let decoded = allocate(capacity_samples, || 0.0)?;

    let ring = Arc::new(StreamingVoiceRing {
        slots,
        capacity_frames,
        sample_rate,
        channels,
        read_position: AtomicU64::new(0),
        write_position: AtomicU64::new(0),
        flush_position: AtomicU64::new(0),
        control: AtomicU64::new(INITIAL_GENERATION),
        ended_generation: AtomicU64::new(0),
        consumer_ended_generation: AtomicU64::new(0),
        consumed_frames: AtomicU64::new(0),
        playback: playback::PlaybackCursor::default(),
        deferred_playback: AtomicBool::new(false),
        pending_playback: AtomicUsize::new(0),
        underrun_frames: AtomicU64::new(0),
        consumer_claimed: AtomicBool::new(false),
        consumer_active: AtomicBool::new(false),
        primed: AtomicBool::new(false),
    });

    Some((
        StreamingVoiceProducer {
            ring: Arc::clone(&ring),
            write_position: 0,
            generation: INITIAL_GENERATION,
            finished: false,
        },
        StreamingVoiceConsumer {
            ring,
            delivery: None,
            decoded,
        },
    ))
}

struct StreamingVoiceRing {
    /// Interleaved samples as `f32` bits. The unique producer stores a frame
    /// only while the read cursor marks it free, and the claimed consumer loads
    /// it only after the write cursor publishes it, so the Release/Acquire
    /// cursor pairs order these Relaxed accesses. During a flush,
    /// CONTROL_ACTIVE keeps the producer from reusing a slot until the
    /// consumer has finished its bulk read.
    slots: Box<[AtomicU32]>,
    capacity_frames: usize,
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
    primed: AtomicBool,
}

impl StreamingVoiceRing {
    fn buffered_frames(&self) -> usize {
        // Loading the read cursor first makes a concurrent read only age this
        // snapshot; it cannot combine a newer read with an older write.
        let read_position = self.read_position.load(Ordering::Acquire);
        let write_position = self.write_position.load(Ordering::Acquire);
        self.queued_frames(read_position, write_position)
    }

    /// Complete frames from `read` to `write`, capped at the capacity so a
    /// stale pair never reports more than the ring holds.
    fn queued_frames(&self, read: u64, write: u64) -> usize {
        // The cap is a `usize`, so the capped count fits one.
        write.wrapping_sub(read).min(self.capacity_frames as u64) as usize
    }

    /// The first sample slot of the frame at `position`.
    fn slot_start(&self, position: u64) -> usize {
        // The remainder is below the `usize` capacity, so it fits one.
        (position % self.capacity_frames as u64) as usize * usize::from(self.channels)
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
    ring: Arc<StreamingVoiceRing>,
    write_position: u64,
    generation: u64,
    finished: bool,
}

impl StreamingVoiceProducer {
    pub(crate) fn prime(&self) {
        self.ring.primed.store(true, Ordering::Release);
    }

    pub(crate) fn consumer_released(&self) -> bool {
        !self.ring.consumer_active.load(Ordering::Acquire) && Arc::strong_count(&self.ring) == 1
    }

    /// Writes as many complete interleaved frames as the fixed ring can hold.
    /// The return value is a frame count; an incomplete trailing frame is not
    /// written.
    pub fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        if self.finished {
            return 0;
        }

        let channels = usize::from(self.ring.channels);
        let input_frames = samples.len() / channels;
        let read_position = self.ring.read_position.load(Ordering::Acquire);
        let buffered_frames = self.ring.queued_frames(read_position, self.write_position);
        let writable_frames = self.ring.capacity_frames - buffered_frames;
        let frames_to_write = input_frames.min(writable_frames);

        for frame in 0..frames_to_write {
            let ring_start = self
                .ring
                .slot_start(self.write_position.wrapping_add(frame as u64));
            let input_start = frame * channels;
            for channel in 0..channels {
                // This frame is outside the consumer's published read range;
                // the Release store of write_position publishes it.
                self.ring.slots[ring_start + channel]
                    .store(samples[input_start + channel].to_bits(), Ordering::Relaxed);
            }
        }

        self.write_position = self.write_position.wrapping_add(frames_to_write as u64);
        self.ring
            .write_position
            .store(self.write_position, Ordering::Release);
        if self.buffered_frames() >= self.ring.capacity_frames.div_ceil(4) {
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

    #[cfg(test)]
    pub(crate) fn flush_with_test_hook(&mut self, published: impl FnOnce()) -> u64 {
        self.flush_after_publish(published)
    }

    fn flush_after_publish(&mut self, published: impl FnOnce()) -> u64 {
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
        self.ring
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
        self.ring.capacity_frames
    }

    pub fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.ring.channels
    }

    #[cfg(test)]
    pub(crate) fn allocated_sample_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.ring.slots)
    }

    /// Starts this empty, unclaimed ring at `position` instead of 0, as if
    /// that many frames had already streamed through it.
    #[cfg(test)]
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
    }
}

impl fmt::Debug for StreamingVoiceProducer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceProducer")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field("capacity_frames", &self.ring.capacity_frames)
            .field("generation", &self.generation)
            .field("finished", &self.finished)
            .finish()
    }
}

pub struct StreamingVoiceConsumer {
    ring: Arc<StreamingVoiceRing>,
    delivery: Option<crate::voice::monitor::delivery::DeliveryQueue>,
    /// The claimed source's resample input, allocated with the ring so that
    /// claiming on the audio thread never allocates.
    decoded: Box<[f32]>,
}

/// Observes a streaming voice without the right to claim it or the claimed
/// source's sample storage.
#[derive(Clone)]
pub struct StreamingVoiceMonitor {
    ring: Arc<StreamingVoiceRing>,
}

impl StreamingVoiceMonitor {
    pub fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.ring.channels
    }

    pub fn capacity_frames(&self) -> usize {
        self.ring.capacity_frames
    }

    pub fn cursor(&self) -> Option<StreamingVoiceCursor> {
        self.ring.cursor()
    }

    /// Returns cumulative missing source frames replaced with silence.
    /// Multichannel frames count once; flushes and end-of-stream tails are not
    /// underruns.
    pub fn underrun_frames(&self) -> u64 {
        self.ring.underrun_frames.load(Ordering::Acquire)
    }

    /// Returns a snapshot of complete frames currently queued in the ring.
    pub fn buffered_frames(&self) -> usize {
        self.ring.buffered_frames()
    }

    /// Returns whether the one-shot consumer token has ever been claimed.
    pub fn is_claimed(&self) -> bool {
        self.ring.consumer_claimed.load(Ordering::Acquire)
    }

    /// Returns whether the claimed source is still active.
    pub fn is_active(&self) -> bool {
        self.ring.consumer_active.load(Ordering::Acquire)
            || self.ring.pending_playback.load(Ordering::Acquire) != 0
    }

    /// Returns the generation whose final queued frame the consumer drained.
    ///
    /// A voice stopped or stolen before reaching its matching end marker does
    /// not publish a generation here.
    pub fn ended_generation(&self) -> Option<u64> {
        let generation = self.ring.consumer_ended_generation.load(Ordering::Acquire);
        if self.ring.deferred_playback.load(Ordering::Acquire) {
            let cursor = self.cursor()?;
            if cursor.generation != generation
                || cursor.consumed_frames < self.ring.consumed_frames.load(Ordering::Acquire)
            {
                return None;
            }
        }
        (generation != 0).then_some(generation)
    }

    /// Returns whether this handle is the ring's only remaining owner.
    ///
    /// An off-thread owner can use this after a voice becomes inactive to
    /// ensure the audio thread has released its `Arc` before reclaiming the
    /// fixed ring allocation.
    pub fn is_released(&self) -> bool {
        !self.is_active() && Arc::strong_count(&self.ring) == 1
    }
}

impl fmt::Debug for StreamingVoiceMonitor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceMonitor")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field("capacity_frames", &self.ring.capacity_frames)
            .finish()
    }
}

impl StreamingVoiceConsumer {
    /// Returns a handle that observes this voice after the consumer is
    /// claimed or moved.
    pub fn monitor(&self) -> StreamingVoiceMonitor {
        StreamingVoiceMonitor {
            ring: Arc::clone(&self.ring),
        }
    }

    #[cfg(test)]
    pub(crate) fn allocated_sample_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.decoded)
    }

    /// Turns the one-shot token into the ring's source. Each ring has exactly
    /// one consumer and claiming consumes it, so a claim always succeeds.
    pub(crate) fn claim(self) -> StreamingVoiceSource {
        let Self {
            ring,
            delivery,
            decoded,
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
            ring,
            delivery,
            read_position,
            generation,
            decoded,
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
            .field("capacity_frames", &self.ring.capacity_frames)
            .finish_non_exhaustive()
    }
}

pub struct StreamingVoiceSource {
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
    pub(crate) fn underrun_frames(&self) -> u64 {
        self.ring.underrun_frames.load(Ordering::Acquire)
    }
}

pub(crate) mod playback;
mod read;

impl fmt::Debug for StreamingVoiceSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamingVoiceSource")
            .field("sample_rate", &self.ring.sample_rate)
            .field("channels", &self.ring.channels)
            .field("capacity_frames", &self.ring.capacity_frames)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl Drop for StreamingVoiceSource {
    fn drop(&mut self) {
        self.ring.consumer_active.store(false, Ordering::Release);
    }
}

pub(crate) struct StreamingRead {
    pub(crate) frames_read: usize,
    pub(crate) status: StreamingReadStatus,
    pub(crate) generation_changed: bool,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamingReadStatus {
    Running,
    Flushed,
    Ended,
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
