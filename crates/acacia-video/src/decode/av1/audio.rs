//! The canonical profile's audio track: Opus, decoded in Rust.
//!
//! Symphonia demuxes Opus but does not decode it, so this drives `ropus` -- a
//! port of the xiph decoder's fixed-point path, which is the one RFC 6716
//! defines conformance against. Opus always decodes to 48 kHz, so unlike the
//! FFmpeg path there is no resampler here and nothing to configure.
//!
//! The whole track is decoded at open, which matches what the FFmpeg backend
//! does today and what [`VideoAudioTrack`] can express: one shared buffer of
//! interleaved samples. Streaming it is a change to the *mixer* rather than to
//! this module or to the trait -- every voice `acacia-audio` can start holds one
//! `Arc<[f32]>`, so a decoder handing out sample buffers would have them
//! concatenated into the same allocation by the caller.

use super::demux::Demuxer;
use crate::decode::{VideoAudioTrack, VideoError};
use crate::format::VideoAudioCodec;

/// The same ceiling the FFmpeg path enforces, for the same reason: a clip's
/// decoded audio is held whole, so a long one has to be refused rather than
/// allowed to take the process down.
const MAX_DECODED_AUDIO_BYTES: usize = 512 * 1024 * 1024;

/// Opus decodes at exactly one rate. The encoder's original rate is recorded
/// in `OpusHead` but is not what comes out.
const OUTPUT_SAMPLE_RATE: u32 = 48_000;

/// The longest frame Opus can carry, 120 ms at 48 kHz, per channel.
const MAX_FRAME_SAMPLES: usize = 5_760;

/// Decode `demuxer`'s whole audio track, trimmed to `video_duration`.
///
/// The demuxer is consumed: draining audio walks past every video packet, so a
/// caller that wants both opens a second demuxer over the same shared source.
/// `None` means the container has no audio track, never that decoding failed.
pub(crate) fn decode_track(
    mut demuxer: Demuxer,
    video_duration: f64,
) -> Result<Option<VideoAudioTrack>, VideoError> {
    let Some(track) = demuxer.audio() else {
        return Ok(None);
    };
    let metadata = track.metadata.clone();
    if metadata.codec != VideoAudioCodec::Opus {
        return Err(VideoError::Unsupported(format!(
            "the Rust audio path decodes Opus, not {}",
            metadata.codec
        )));
    }
    let channels = match metadata.channels {
        1 => ropus::Channels::Mono,
        2 => ropus::Channels::Stereo,
        // Opus carries more through its multistream mapping, which is a
        // separate decoder and a separate channel-order contract. Failing here
        // rather than at probe is deliberate: the channel count is not part of
        // a decode request, so this is only knowable by opening.
        other => {
            return Err(VideoError::Unsupported(format!(
                "Opus with {other} channels needs the multistream decoder"
            )))
        }
    };
    let count = usize::from(metadata.channels);
    let pre_skip = pre_skip(track.extra_data.as_deref());

    validate_duration_limit(video_duration, metadata.channels)?;

    let mut decoder = ropus::Decoder::new(OUTPUT_SAMPLE_RATE, channels)
        .map_err(|error| VideoError::Decode(format!("open Opus decoder: {error:?}")))?;
    let mut samples: Vec<f32> = Vec::new();
    let mut frame = vec![0.0f32; MAX_FRAME_SAMPLES * count];

    while let Some(packet) = demuxer.next_audio_packet()? {
        let decoded = decoder
            .decode_float(&packet.data, &mut frame, ropus::DecodeMode::Normal)
            .map_err(|error| VideoError::Decode(format!("decode Opus packet: {error:?}")))?;
        let decoded = decoded * count;
        ensure_sample_limit(samples.len() + decoded)?;
        samples
            .try_reserve(decoded)
            .map_err(|_| VideoError::Decode("decoded audio allocation is too large".into()))?;
        samples.extend_from_slice(&frame[..decoded]);
    }

    if samples.is_empty() {
        return Ok(None);
    }

    // The encoder primed the decoder with samples that precede the signal.
    // They are real output and have to be dropped, or every clip starts late
    // by the priming length -- 6.5 ms at the usual 312.
    let skip = (pre_skip * count).min(samples.len());
    samples.drain(..skip);

    fit_to_video_duration(&mut samples, metadata.channels, video_duration)?;
    Ok(Some(VideoAudioTrack {
        samples: samples.into(),
        sample_rate: OUTPUT_SAMPLE_RATE,
        channels: metadata.channels,
    }))
}

/// The encoder's priming sample count, from the `OpusHead` setup bytes.
///
/// Symphonia leaves a Matroska track's `delay` empty and its packets' trims at
/// zero, so this header is where the count is. A container that omits it gets
/// zero, which plays slightly early rather than failing.
fn pre_skip(extra_data: Option<&[u8]>) -> usize {
    extra_data
        .filter(|data| data.len() >= 12 && data.starts_with(b"OpusHead"))
        .map(|data| usize::from(u16::from_le_bytes([data[10], data[11]])))
        .unwrap_or(0)
}

/// Pad or truncate so the audio spans exactly the video's duration.
///
/// A container states the two independently and they routinely disagree by a
/// packet. Matching them here is what lets the mixer treat one clip as one
/// timeline rather than reconciling two.
fn fit_to_video_duration(
    samples: &mut Vec<f32>,
    channels: u16,
    duration: f64,
) -> Result<(), VideoError> {
    if !duration.is_finite() || duration <= 0.0 {
        return Ok(());
    }
    let target_frames = duration * f64::from(OUTPUT_SAMPLE_RATE);
    if target_frames > usize::MAX as f64 {
        return Err(VideoError::Decode(
            "video duration is too large for decoded audio".into(),
        ));
    }
    let target = (target_frames.round() as usize)
        .checked_mul(usize::from(channels))
        .ok_or_else(|| VideoError::Decode("decoded audio size overflow".into()))?;
    ensure_sample_limit(target)?;
    if target > samples.len() {
        samples
            .try_reserve(target - samples.len())
            .map_err(|_| VideoError::Decode("decoded audio allocation is too large".into()))?;
    }
    samples.resize(target, 0.0);
    Ok(())
}

/// Refuse a clip whose stated duration alone would exceed the ceiling, before
/// a single packet is decoded.
fn validate_duration_limit(duration: f64, channels: u16) -> Result<(), VideoError> {
    if !duration.is_finite() || duration <= 0.0 {
        return Ok(());
    }
    let samples = duration * f64::from(OUTPUT_SAMPLE_RATE) * f64::from(channels);
    if !samples.is_finite() || samples > sample_limit() as f64 {
        return Err(over_limit());
    }
    Ok(())
}

fn ensure_sample_limit(samples: usize) -> Result<(), VideoError> {
    if samples > sample_limit() {
        return Err(over_limit());
    }
    Ok(())
}

fn sample_limit() -> usize {
    MAX_DECODED_AUDIO_BYTES / std::mem::size_of::<f32>()
}

fn over_limit() -> VideoError {
    VideoError::Unsupported(format!(
        "decoded audio exceeds the {} MiB per-clip limit",
        MAX_DECODED_AUDIO_BYTES / (1024 * 1024)
    ))
}
