use std::sync::Arc;

use crate::{AudioClip, AudioDecoder, AudioError};

pub(crate) const DECODE_CHUNK_FRAMES: usize = 4096;

pub(crate) fn sample_capacity(frames: u64, channels: u16) -> Result<usize, AudioError> {
    let samples = frames
        .checked_mul(u64::from(channels))
        .and_then(|samples| usize::try_from(samples).ok())
        .filter(|samples| *samples <= isize::MAX as usize / size_of::<f32>())
        .ok_or_else(|| super::decode_error("decoded audio sample capacity overflows"))?;
    Ok(samples)
}

/// Includes both the growable decode storage and final shared allocation at
/// conversion, plus the fixed staging chunk. Decoder-private working memory
/// is outside the sample payload budget.
pub(crate) fn working_bytes(frames: u64, channels: u16) -> Result<u64, AudioError> {
    (sample_capacity(frames, channels)? as u64)
        .checked_mul(8)
        .and_then(|bytes| bytes.checked_add(DECODE_CHUNK_FRAMES as u64 * u64::from(channels) * 4))
        .ok_or_else(|| super::decode_error("decoded audio reservation overflows"))
}

pub(crate) fn decode_buffered(
    decoder: &mut dyn AudioDecoder,
    frame_limit: Option<u64>,
    metadata: Arc<crate::AudioClipMetadata>,
) -> Result<AudioClip, AudioError> {
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    if sample_rate == 0 || channels == 0 || usize::from(channels) > crate::MAX_AUDIO_CHANNELS {
        return Err(crate::AudioError::InvalidClipMetadata);
    }
    let capacity = frame_limit
        .map(|frames| sample_capacity(frames, channels))
        .transpose()?;
    let mut samples = Vec::new();
    if let Some(capacity) = capacity {
        samples
            .try_reserve_exact(capacity)
            .map_err(|_| super::decode_error("decoded audio allocation failed"))?;
    }
    let total_frames = decode_chunks(decoder, frame_limit, |chunk| {
        samples.extend_from_slice(chunk)
    })?;
    Ok(AudioClip {
        metadata,
        load_type: crate::AudioClipLoadType::Buffer,
        data: crate::AudioClipData::Buffer(Arc::from(samples)),
        sample_rate,
        channels,
        frames: total_frames,
        duration: total_frames as f64 / f64::from(sample_rate),
    })
}

pub(crate) fn scan_frames(decoder: &mut dyn AudioDecoder, limit: u64) -> Result<u64, AudioError> {
    decode_chunks(decoder, Some(limit), |_| {})
}

fn decode_chunks(
    decoder: &mut dyn AudioDecoder,
    frame_limit: Option<u64>,
    mut consume: impl FnMut(&[f32]),
) -> Result<u64, AudioError> {
    let channel_count = usize::from(decoder.channels());
    if channel_count == 0 || channel_count > crate::MAX_AUDIO_CHANNELS || decoder.sample_rate() == 0
    {
        return Err(AudioError::InvalidClipMetadata);
    }
    let mut chunk = vec![0.0; DECODE_CHUNK_FRAMES * channel_count];
    let mut total = 0u64;
    loop {
        let frames = decoder.decode(&mut chunk, DECODE_CHUNK_FRAMES)?;
        if frames == 0 {
            break;
        }
        if frames > DECODE_CHUNK_FRAMES {
            return Err(super::decode_error("decoder returned too many frames"));
        }
        let next = total
            .checked_add(frames as u64)
            .ok_or_else(|| super::decode_error("decoded audio length overflow"))?;
        if frame_limit.is_some_and(|limit| next > limit) {
            return Err(super::decode_error(
                "decoded audio exceeds its frame reservation",
            ));
        }
        consume(&chunk[..frames * channel_count]);
        total = next;
    }
    Ok(total)
}
