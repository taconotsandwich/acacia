use super::*;
use std::sync::atomic::AtomicU32;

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
    pub(super) capacity_frames: usize,
    channels: usize,
    /// This storage's own publication cursor. It stops advancing once the
    /// producer replaces the storage, so a read still on the old storage never
    /// consumes frames published only to the new one.
    pub(super) write_position: AtomicU64,
}

impl StreamBuffer {
    pub(super) fn new(capacity_frames: usize, channels: u16, write_position: u64) -> Option<Self> {
        let channels = usize::from(channels);
        Some(Self {
            slots: allocate(capacity_frames.checked_mul(channels)?, || {
                AtomicU32::new(0.0f32.to_bits())
            })?,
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

pub(crate) fn streaming_voice_with_capacity(
    sample_rate: u32,
    channels: u16,
    capacity_frames: usize,
    decoded_frames: usize,
    drift: Option<AudioInputDriftOptions>,
) -> Option<(StreamingVoiceProducer, StreamingVoiceConsumer)> {
    if sample_rate == 0 || channels == 0 || capacity_frames == 0 || decoded_frames == 0 {
        return None;
    }

    let buffer = Arc::new(StreamBuffer::new(capacity_frames, channels, 0)?);
    let decoded = allocate(decoded_frames.checked_mul(usize::from(channels))?, || 0.0)?;

    let ring = Arc::new(StreamingVoiceRing {
        drift: drift.map(|options| {
            DriftMeter::new(
                options,
                capacity_frames.div_ceil(4).min(u32::MAX as usize) as u32,
            )
        }),
        pending_buffer: Mailbox::default(),
        retired_buffer: Mailbox::default(),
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

    Some((
        StreamingVoiceProducer {
            buffer: Arc::clone(&buffer),
            resize_pending: false,
            prebuffer_percent: crate::stream::buffers::default_prebuffer_percent(),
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

impl StreamingVoiceProducer {
    pub(crate) fn set_prebuffer_percent(&mut self, percent: u32) {
        self.prebuffer_percent = percent;
        if self.buffered_frames() >= self.prebuffer_frames() {
            self.prime();
        }
    }

    pub(crate) fn prebuffer_frames(&self) -> usize {
        crate::stream::buffers::threshold_frames(
            self.buffer.capacity_frames,
            self.prebuffer_percent,
        )
    }
}
