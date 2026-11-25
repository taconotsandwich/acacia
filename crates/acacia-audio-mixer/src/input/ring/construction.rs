use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

/// A ring holding `capacity_frames` frames of `channels` interleaved
/// samples, stamped with `clock`.
pub fn capture_ring(
    capacity_frames: usize,
    channels: usize,
    sample_rate: u32,
    clock: Arc<DspClock>,
    memory: &AudioMemory,
) -> Result<(CaptureWriter, CaptureReader), AudioError> {
    ring(
        capacity_frames,
        capacity_frames,
        channels,
        sample_rate,
        clock,
        true,
        Some(memory),
    )
}
test_access! {

pub(crate) fn pcm_ring(
    capacity_frames: usize,
    capacity_blocks: usize,
    channels: usize,
    sample_rate: u32,
    clock: Arc<DspClock>,
    memory: Option<&AudioMemory>,
) -> Result<(CaptureWriter, CaptureReader), AudioError> {
    ring(
        capacity_frames,
        capacity_blocks,
        channels,
        sample_rate,
        clock,
        false,
        memory,
    )
}
}

fn ring(
    capacity_frames: usize,
    capacity_blocks: usize,
    channels: usize,
    sample_rate: u32,
    clock: Arc<DspClock>,
    subscribable: bool,
    memory: Option<&AudioMemory>,
) -> Result<(CaptureWriter, CaptureReader), AudioError> {
    let channels = channels.max(1);
    let capacity_blocks = capacity_blocks.max(1);
    let samples = capacity_frames
        .max(1)
        .checked_mul(channels)
        .ok_or_else(storage_error)?;
    let sample_bytes = samples
        .checked_mul(size_of::<f32>())
        .ok_or_else(storage_error)?;
    let block_bytes = capacity_blocks
        .checked_mul(size_of::<CaptureBlock>())
        .ok_or_else(storage_error)?;
    let bytes = sample_bytes
        .checked_add(block_bytes)
        .and_then(|bytes| {
            bytes.checked_add(
                size_of::<rtrb::RingBuffer<f32>>()
                    + size_of::<rtrb::RingBuffer<CaptureBlock>>()
                    + size_of::<MemoryReservation>()
                    + size_of::<CaptureShared>(),
            )
        })
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(storage_error)?;
    let category = if subscribable {
        AudioMemoryCategory::Streams
    } else {
        AudioMemoryCategory::Analysis
    };
    let mut reservation = memory
        .map(|memory| memory.reserve(category, bytes as u64))
        .transpose()?;
    let (control, subscriptions) = if subscribable {
        let (control, writer) = acacia_audio_pcm::input::channel(
            acacia_audio_pcm::AudioPcmFormat {
                sample_rate,
                channels: channels as u16,
            },
            Arc::clone(&clock),
            memory,
        )?;
        (Some(Mutex::new(control)), Some(writer))
    } else {
        (None, None)
    };
    let shared_reservation = reservation
        .as_mut()
        .map(|reservation| reservation.split(size_of::<CaptureShared>() as u64));
    let ring_reservation = reservation.map(Arc::new);
    let (producer, consumer) = rtrb::RingBuffer::new(samples);
    let (block_tx, block_rx) = rtrb::RingBuffer::new(capacity_blocks);
    let shared = Arc::new(CaptureShared {
        capture_clock: subscribable.then(|| Arc::clone(&clock)),
        memory: if subscribable { memory.cloned() } else { None },
        subscriptions: control,
        _reservation: shared_reservation,
        ..Default::default()
    });
    let writer = CaptureWriter {
        capture_epoch: shared.capture_epoch(),
        subscriptions,
        producer,
        blocks: block_tx,
        device_frames: 0,
        #[cfg(any(
            test,
            feature = "test-support",
            all(not(target_arch = "wasm32"), not(target_os = "android"))
        ))]
        sample_rate: sample_rate.max(1),
        channels,
        captured: 0,
        last_source_frame: None,
        shared: Arc::clone(&shared),
        clock,
        _ring_reservation: ring_reservation.clone(),
    };
    let reader = CaptureReader {
        consumer,
        blocks: block_rx,
        pending: None,
        offset: 0,
        next_source_frame: None,
        sample_rate: sample_rate.max(1),
        channels,
        consumed: 0,
        shared,
        _ring_reservation: ring_reservation,
    };
    Ok((writer, reader))
}
test_access! {

fn storage_error() -> AudioError {
    AudioError::InvalidParameter {
        name: "PCM ring memory",
        reason: "allocation capacity overflows",
    }
}
}
