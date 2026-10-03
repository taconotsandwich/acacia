use super::*;

pub(crate) fn streaming_voice_with_capacity(
    sample_rate: u32,
    channels: u16,
    capacity_frames: usize,
    decoded_frames: usize,
    drift: Option<AudioInputDriftOptions>,
) -> Option<(StreamingVoiceProducer, StreamingVoiceConsumer)> {
    if sample_rate == 0 || channels == 0 || capacity_frames == 0 {
        return None;
    }
    let capacity_samples = capacity_frames.checked_mul(usize::from(channels))?;

    let slots = allocate(capacity_samples, || AtomicU32::new(0.0f32.to_bits()))?;
    let decoded = allocate(
        decoded_frames
            .max(capacity_frames)
            .checked_mul(usize::from(channels))?,
        || 0.0,
    )?;

    let ring = Arc::new(StreamingVoiceRing {
        drift: drift.map(|options| {
            DriftMeter::new(
                options,
                capacity_frames.div_ceil(4).min(u32::MAX as usize) as u32,
            )
        }),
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
        primed: Arc::new(AtomicBool::new(false)),
    });

    Some((
        StreamingVoiceProducer {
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
        },
    ))
}
