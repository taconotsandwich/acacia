use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::atomic::AtomicU32;

/// Creates the producer and one-shot consumer token for a streaming voice.
///
/// Allocation and all producer methods run off the audio thread. Claiming the
/// token and pulling from the claimed source run on the audio thread; those
/// operations only touch prepared storage and atomics, never allocate, lock,
/// wait, or make syscalls. Resizing preserves the fixed resampler scratch space.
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
    streaming_voice_with_drift(sample_rate, channels, latency_ms, None, None).ok()
}

pub fn streaming_voice_with_drift(
    sample_rate: u32,
    channels: u16,
    latency_ms: u32,
    drift: Option<AudioInputDriftOptions>,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(StreamingVoiceProducer, StreamingVoiceConsumer), acacia_audio_core::AudioError> {
    if sample_rate == 0 || channels == 0 || latency_ms == 0 {
        return Err(storage_error());
    }

    let capacity_frames_u64 = u64::from(sample_rate)
        .checked_mul(u64::from(latency_ms))
        .and_then(|frames| frames.checked_add(999))
        .ok_or_else(storage_error)?
        / 1_000;
    let capacity_frames =
        usize::try_from(capacity_frames_u64.max(1)).map_err(|_| storage_error())?;
    streaming_voice_with_capacity(
        sample_rate,
        channels,
        capacity_frames,
        capacity_frames,
        drift,
        memory,
    )
}

/// PCM storage for one ring capacity.
pub(super) struct StreamBuffer {
    /// Interleaved samples as `f32` bits. The unique producer stores a frame
    /// only while the read cursor marks it free, and the claimed consumer loads
    /// it only after this storage's write cursor publishes it, so the
    /// Release/Acquire cursor pairs order these Relaxed accesses. During a
    /// flush, CONTROL_ACTIVE keeps the producer from reusing a slot until the
    /// consumer has finished its bulk read. On replacement, the producer
    /// copies unread frames while both sides only load the old storage, then
    /// stores only to the new storage.
    pub(super) slots: Box<[AtomicU32]>,
    /// Released after `slots` is freed.
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    pub(super) capacity_frames: usize,
    channels: usize,
    /// This storage's own publication cursor. It stops advancing once the
    /// producer replaces the storage, so a read still on the old storage never
    /// consumes frames published only to the new one.
    pub(super) write_position: AtomicU64,
}

impl StreamBuffer {
    pub(super) fn new(
        capacity_frames: usize,
        channels: u16,
        write_position: u64,
        reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    ) -> Option<Self> {
        let channels = usize::from(channels);
        Some(Self {
            slots: allocate(capacity_frames.checked_mul(channels)?, || {
                AtomicU32::new(0.0f32.to_bits())
            })?,
            _reservation: reservation,
            capacity_frames,
            channels,
            write_position: AtomicU64::new(write_position),
        })
    }

    /// Complete frames from `read` to `write`, capped at the capacity so a
    /// stale pair never reports more than this storage holds.
    pub(super) fn queued_frames(&self, read: u64, write: u64) -> usize {
        // The cap is a `usize`, so the capped count fits one.
        write.wrapping_sub(read).min(self.capacity_frames as u64) as usize
    }

    /// The first sample slot of the frame at `position`.
    pub(super) fn slot_start(&self, position: u64) -> usize {
        // The remainder is below the `usize` capacity, so it fits one.
        (position % self.capacity_frames as u64) as usize * self.channels
    }
}
test_access! {

pub(crate) fn streaming_voice_with_capacity(
    sample_rate: u32,
    channels: u16,
    capacity_frames: usize,
    decoded_frames: usize,
    drift: Option<AudioInputDriftOptions>,
    memory: Option<&acacia_audio_core::AudioMemory>,
) -> Result<(StreamingVoiceProducer, StreamingVoiceConsumer), acacia_audio_core::AudioError> {
    if sample_rate == 0 || channels == 0 || capacity_frames == 0 || decoded_frames == 0 {
        return Err(storage_error());
    }
    let capacity_samples = capacity_frames
        .checked_mul(usize::from(channels))
        .ok_or_else(storage_error)?;
    let decoded_samples = decoded_frames
        .checked_mul(usize::from(channels))
        .ok_or_else(storage_error)?;
    let ring_bytes = sample_bytes(capacity_samples)?;
    let decoded_bytes = sample_bytes(decoded_samples)?;
    let bytes = ring_bytes
        .checked_add(decoded_bytes)
        .ok_or_else(storage_error)?;
    let mut reservation = memory
        .map(|memory| memory.reserve(acacia_audio_core::AudioMemoryCategory::Streams, bytes))
        .transpose()?;

    let buffer = Arc::new(
        StreamBuffer::new(
            capacity_frames,
            channels,
            0,
            reservation
                .as_mut()
                .map(|reservation| reservation.split(ring_bytes)),
        )
        .ok_or_else(storage_error)?,
    );
    let decoded = allocate(decoded_samples, || 0.0).ok_or_else(storage_error)?;

    let ring = Arc::new(StreamingVoiceRing {
        drift: drift.map(|options| {
            DriftMeter::new(
                options,
                capacity_frames.div_ceil(4).min(u32::MAX as usize) as u32,
            )
        }),
        pending_buffer: Mailbox::default(),
        retired_buffer: Mailbox::default(),
        _decoded_reservation: reservation,
        capacity_frames: AtomicUsize::new(capacity_frames),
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
        primed: Arc::new(AtomicBool::new(false)),
    });

    Ok((
        StreamingVoiceProducer {
            memory: memory.cloned(),
            buffer: Arc::clone(&buffer),
            resize_pending: false,
            prebuffer_percent: acacia_audio_codec::stream::buffers::default_prebuffer_percent(),
            ring: Arc::clone(&ring),
            write_position: 0,
            generation: INITIAL_GENERATION,
            finished: false,
        },
        StreamingVoiceConsumer {
            decoder: None,
            trace: None,
            drift: drift.map(|_| Box::default()),
            ring,
            delivery: None,
            decoded,
            buffer: Box::new(buffer),
        },
    ))
}
}

impl StreamingVoiceProducer {
    pub(crate) fn set_prebuffer_percent(&mut self, percent: u32) {
        self.prebuffer_percent = percent;
        if self.buffered_frames() >= self.prebuffer_frames() {
            self.prime();
        }
    }

    pub(crate) fn prebuffer_frames(&self) -> usize {
        acacia_audio_codec::stream::buffers::threshold_frames(
            self.buffer.capacity_frames,
            self.prebuffer_percent,
        )
    }
}

pub(super) fn sample_bytes(samples: usize) -> Result<u64, acacia_audio_core::AudioError> {
    samples
        .checked_mul(std::mem::size_of::<f32>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .map(|bytes| bytes as u64)
        .ok_or_else(storage_error)
}
test_access! {

fn storage_error() -> acacia_audio_core::AudioError {
    acacia_audio_core::AudioError::InvalidParameter {
        name: "stream capacity",
        reason: "must have a valid format and representable, allocatable storage",
    }
}
}

#[cfg(test)]
#[path = "../../tests/stream/memory.rs"]
mod memory_tests;
