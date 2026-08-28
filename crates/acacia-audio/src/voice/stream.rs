use std::cell::UnsafeCell;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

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
    if sample_rate == 0 || channels == 0 {
        return None;
    }

    let capacity_frames_u64 = u64::from(sample_rate)
        .checked_mul(u64::from(STREAMING_VOICE_LATENCY_MS))?
        .checked_add(999)?
        / 1_000;
    let capacity_frames = usize::try_from(capacity_frames_u64.max(1)).ok()?;
    let capacity_samples = capacity_frames.checked_mul(usize::from(channels))?;

    let slots = allocate_samples(capacity_samples)?;
    let decoded_slots = allocate_samples(capacity_samples)?;

    let ring = Arc::new(StreamingVoiceRing {
        slots,
        decoded_slots,
        capacity_frames,
        sample_rate,
        channels,
        read_position: AtomicUsize::new(0),
        write_position: AtomicUsize::new(0),
        flush_position: AtomicUsize::new(0),
        control: AtomicU64::new(INITIAL_GENERATION),
        ended_generation: AtomicU64::new(0),
        consumer_ended_generation: AtomicU64::new(0),
        underrun_frames: AtomicU64::new(0),
        consumer_claimed: AtomicBool::new(false),
        consumer_active: AtomicBool::new(false),
    });

    Some((
        StreamingVoiceProducer {
            ring: Arc::clone(&ring),
            write_position: 0,
            generation: INITIAL_GENERATION,
            finished: false,
        },
        StreamingVoiceConsumer { ring },
    ))
}

struct StreamingVoiceRing {
    slots: Box<[UnsafeCell<f32>]>,
    decoded_slots: Box<[UnsafeCell<f32>]>,
    capacity_frames: usize,
    sample_rate: u32,
    channels: u16,
    read_position: AtomicUsize,
    write_position: AtomicUsize,
    flush_position: AtomicUsize,
    control: AtomicU64,
    ended_generation: AtomicU64,
    consumer_ended_generation: AtomicU64,
    underrun_frames: AtomicU64,
    consumer_claimed: AtomicBool,
    consumer_active: AtomicBool,
}

// SAFETY: The unique producer writes only frames that the released read cursor
// makes free, and the one claimed consumer reads only frames published by the
// write cursor. During a flush, CONTROL_ACTIVE keeps the producer from reusing
// any slot until the consumer has finished its bulk read. Only that claimed
// consumer accesses decoded_slots. Those SPSC rules make every UnsafeCell
// access exclusive even though the allocation is shared.
unsafe impl Sync for StreamingVoiceRing {}

impl StreamingVoiceRing {
    fn buffered_frames(&self) -> usize {
        // Loading the read cursor first makes a concurrent read only age this
        // snapshot; it cannot combine a newer read with an older write.
        let read_position = self.read_position.load(Ordering::Acquire);
        let write_position = self.write_position.load(Ordering::Acquire);
        write_position
            .wrapping_sub(read_position)
            .min(self.capacity_frames)
    }
}

pub struct StreamingVoiceProducer {
    ring: Arc<StreamingVoiceRing>,
    write_position: usize,
    generation: u64,
    finished: bool,
}

impl StreamingVoiceProducer {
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
        let buffered_frames = self
            .write_position
            .wrapping_sub(read_position)
            .min(self.ring.capacity_frames);
        let writable_frames = self.ring.capacity_frames - buffered_frames;
        let frames_to_write = input_frames.min(writable_frames);

        for frame in 0..frames_to_write {
            let ring_frame = self.write_position.wrapping_add(frame) % self.ring.capacity_frames;
            let ring_start = ring_frame * channels;
            let input_start = frame * channels;
            for channel in 0..channels {
                // SAFETY: This frame is outside the consumer's published read
                // range. The unique producer owns it until the Release store of
                // write_position publishes the completed frame.
                unsafe {
                    *self.ring.slots[ring_start + channel].get() = samples[input_start + channel];
                }
            }
        }

        self.write_position = self.write_position.wrapping_add(frames_to_write);
        self.ring
            .write_position
            .store(self.write_position, Ordering::Release);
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
        self.ring
            .slots
            .len()
            .saturating_add(self.ring.decoded_slots.len())
            .saturating_mul(std::mem::size_of::<f32>())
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

#[derive(Clone)]
pub struct StreamingVoiceConsumer {
    ring: Arc<StreamingVoiceRing>,
}

impl StreamingVoiceConsumer {
    pub fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.ring.channels
    }

    pub fn capacity_frames(&self) -> usize {
        self.ring.capacity_frames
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
    }

    /// Returns the generation whose final queued frame the consumer drained.
    ///
    /// A voice stopped or stolen before reaching its matching end marker does
    /// not publish a generation here.
    pub fn ended_generation(&self) -> Option<u64> {
        let generation = self.ring.consumer_ended_generation.load(Ordering::Acquire);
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

    pub(crate) fn claim(self) -> Option<StreamingVoiceSource> {
        let mut source = StreamingVoiceSource {
            ring: self.ring,
            read_position: 0,
            generation: 0,
            owns_activity: false,
        };

        // Publish activity first so a monitor retaining while unclaimed or
        // active cannot observe a released state during the claim transition.
        source
            .ring
            .consumer_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;

        source.owns_activity = true;
        source
            .ring
            .consumer_claimed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;

        let control = source.ring.control.load(Ordering::Acquire);
        let (generation, read_position) = if control & CONTROL_FLAGS == 0 {
            (
                control & GENERATION_MASK,
                source.ring.read_position.load(Ordering::Acquire),
            )
        } else {
            // A token claimed during a flush must synchronize to the final
            // flush position after the producer publishes the stable control.
            (0, 0)
        };

        source.read_position = read_position;
        source.generation = generation;
        Some(source)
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
    read_position: usize,
    generation: u64,
    owns_activity: bool,
}

impl StreamingVoiceSource {
    pub(crate) fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub(crate) fn channels(&self) -> u16 {
        self.ring.channels
    }

    pub(crate) fn read_interleaved(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
    ) -> StreamingRead {
        self.read_interleaved_after_first_frame(output, requested_frames, || {})
    }

    pub(crate) fn pull_interleaved(&mut self, requested_frames: usize) -> StreamingRead {
        let stored_frames = requested_frames.min(self.ring.capacity_frames);
        let stored_samples = stored_frames.saturating_mul(usize::from(self.ring.channels));
        let decoded_pointer = self.ring.decoded_slots.as_ptr().cast::<f32>().cast_mut();
        // SAFETY: The atomically claimed consumer is the only handle that ever
        // accesses decoded_slots, UnsafeCell has the same layout as f32, and
        // stored_samples cannot exceed the fixed allocation. The slice lives
        // only for this synchronous pull.
        let decoded = unsafe { std::slice::from_raw_parts_mut(decoded_pointer, stored_samples) };
        self.read_interleaved(decoded, requested_frames)
    }

    pub(crate) fn decoded_samples(&self, frames: usize) -> &[f32] {
        let samples = frames
            .min(self.ring.capacity_frames)
            .saturating_mul(usize::from(self.ring.channels));
        let decoded_pointer = self.ring.decoded_slots.as_ptr().cast::<f32>();
        // SAFETY: Only this claimed consumer accesses decoded_slots, UnsafeCell
        // has the same layout as f32, and pull_interleaved initialized the
        // returned prefix before use.
        unsafe { std::slice::from_raw_parts(decoded_pointer, samples) }
    }

    #[cfg(test)]
    pub(crate) fn read_interleaved_with_test_hook(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
        after_first_frame: impl FnOnce(),
    ) -> StreamingRead {
        self.read_interleaved_after_first_frame(output, requested_frames, after_first_frame)
    }

    fn read_interleaved_after_first_frame(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
        after_first_frame: impl FnOnce(),
    ) -> StreamingRead {
        output.fill(0.0);

        let channels = usize::from(self.ring.channels);
        let stored_frames = (output.len() / channels).min(requested_frames);

        let control = self.ring.control.load(Ordering::Acquire);
        if control & CONTROL_FLAGS != 0 {
            return StreamingRead::flushed(stored_frames);
        }

        let active_control = control | CONTROL_ACTIVE;
        if self
            .ring
            .control
            .compare_exchange(control, active_control, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return StreamingRead::flushed(stored_frames);
        }
        let active_read = ActiveRead::new(&self.ring.control);

        let generation = control & GENERATION_MASK;
        if generation != self.generation {
            self.generation = generation;
            self.read_position = self.ring.flush_position.load(Ordering::Acquire);
        }

        let published_write = self.ring.write_position.load(Ordering::Acquire);
        let available_frames = published_write
            .wrapping_sub(self.read_position)
            .min(self.ring.capacity_frames)
            .min(stored_frames);

        let mut after_first_frame = Some(after_first_frame);
        for frame in 0..available_frames {
            let ring_frame = self.read_position.wrapping_add(frame) % self.ring.capacity_frames;
            let ring_start = ring_frame * channels;
            let output_start = frame * channels;
            for channel in 0..channels {
                // SAFETY: The Acquire load of write_position published this
                // frame, and CONTROL_ACTIVE prevents a flush from reclaiming it
                // until this bulk read clears that flag.
                output[output_start + channel] =
                    unsafe { *self.ring.slots[ring_start + channel].get() };
            }
            if let Some(after_first_frame) = after_first_frame.take() {
                after_first_frame();
            }
        }

        let new_read_position = self.read_position.wrapping_add(available_frames);
        self.ring
            .read_position
            .store(new_read_position, Ordering::Release);
        let ended = self.ring.ended_generation.load(Ordering::Acquire) == generation
            && new_read_position == self.ring.write_position.load(Ordering::Acquire);
        let previous_control = active_read.finish();

        if previous_control != active_control {
            output.fill(0.0);
            return StreamingRead::flushed(stored_frames);
        }

        self.read_position = new_read_position;
        let missing_frames = requested_frames - available_frames;
        if missing_frames > 0 && !ended {
            self.ring
                .underrun_frames
                .fetch_add(missing_frames as u64, Ordering::Relaxed);
        }
        if ended {
            self.ring
                .consumer_ended_generation
                .store(generation, Ordering::Release);
        }

        StreamingRead {
            frames_output: if ended {
                available_frames
            } else {
                stored_frames
            },
            status: if ended {
                StreamingReadStatus::Ended
            } else {
                StreamingReadStatus::Running
            },
        }
    }
}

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
        if self.owns_activity {
            self.ring.consumer_active.store(false, Ordering::Release);
        }
    }
}

pub(crate) struct StreamingRead {
    pub(crate) frames_output: usize,
    pub(crate) status: StreamingReadStatus,
}

impl StreamingRead {
    fn flushed(frames_output: usize) -> Self {
        Self {
            frames_output,
            status: StreamingReadStatus::Flushed,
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

fn allocate_samples(samples: usize) -> Option<Box<[UnsafeCell<f32>]>> {
    let mut slots = Vec::new();
    slots.try_reserve_exact(samples).ok()?;
    slots.resize_with(samples, || UnsafeCell::new(0.0));
    Some(slots.into_boxed_slice())
}
