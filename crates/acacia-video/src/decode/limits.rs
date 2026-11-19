//! Resource ceilings shared by import inspection and runtime decoding.

use super::VideoError;

pub const MAX_WIDTH: u32 = 7_680;
pub const MAX_HEIGHT: u32 = 4_320;
pub const MAX_PIXELS_PER_FRAME: u32 = MAX_WIDTH * MAX_HEIGHT;
pub const MAX_FRAME_RATE: f32 = 240.0;
pub const MAX_DURATION_SECONDS: f64 = 4.0 * 60.0 * 60.0;
pub const MAX_STREAMS: usize = 16;
pub const MAX_AUDIO_CHANNELS: u16 = 8;
pub const MAX_AUDIO_SAMPLE_RATE: u32 = 192_000;
pub const MAX_SOURCE_METADATA_BYTES: u64 = 1024 * 1024;
pub const MAX_DECODE_WORK: f64 = 1e12;

/// Bytes the runtime will inspect before the first Matroska media cluster.
pub(crate) const MAX_HEADER_BYTES: usize = 512 * 1024;
/// Matroska tags are not used during playback, so they have a tighter runtime
/// ceiling than the aggregate author-metadata limit used during import.
pub(crate) const MAX_MATROSKA_TAG_BYTES: u64 = 64 * 1024;
pub(crate) const MAX_HEADER_ELEMENTS: usize = 8_192;

#[cfg(feature = "audio")]
pub(crate) fn supported_stream_channels(channels: u16) -> Result<u16, u16> {
    match channels {
        1 | 2 => Ok(channels),
        unsupported => Err(unsupported),
    }
}

#[cfg(feature = "audio")]
pub(crate) fn validate_stream_channels(channels: u16) -> Result<u16, VideoError> {
    supported_stream_channels(channels).map_err(|channels| {
        VideoError::Unsupported(format!(
            "Opus with {channels} channels needs the multistream decoder"
        ))
    })
}

pub(crate) fn resolution_exceeds(width: u32, height: u32) -> bool {
    width > MAX_WIDTH
        || height > MAX_HEIGHT
        || u64::from(width) * u64::from(height) > u64::from(MAX_PIXELS_PER_FRAME)
}

pub(crate) fn validate_dimensions(width: u32, height: u32) -> Result<(), VideoError> {
    if width > MAX_WIDTH {
        return Err(over_limit("picture width", width, MAX_WIDTH, " pixels"));
    }
    if height > MAX_HEIGHT {
        return Err(over_limit("picture height", height, MAX_HEIGHT, " pixels"));
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > u64::from(MAX_PIXELS_PER_FRAME) {
        return Err(over_limit(
            "picture size",
            pixels,
            MAX_PIXELS_PER_FRAME,
            " pixels per frame",
        ));
    }
    Ok(())
}

pub(crate) fn validate_stream_count(streams: usize) -> Result<(), VideoError> {
    if streams > MAX_STREAMS {
        return Err(over_limit("stream count", streams, MAX_STREAMS, " streams"));
    }
    Ok(())
}

pub(crate) fn validate_audio(channels: usize, sample_rate: u32) -> Result<(), VideoError> {
    if channels > usize::from(MAX_AUDIO_CHANNELS) {
        return Err(over_limit(
            "audio channel count",
            channels,
            MAX_AUDIO_CHANNELS,
            " channels",
        ));
    }
    if sample_rate > MAX_AUDIO_SAMPLE_RATE {
        return Err(over_limit(
            "audio sample rate",
            sample_rate,
            MAX_AUDIO_SAMPLE_RATE,
            " Hz",
        ));
    }
    Ok(())
}

pub(crate) fn validate_timing(
    width: u32,
    height: u32,
    frame_rate: f32,
    duration: f64,
) -> Result<(), VideoError> {
    if !frame_rate.is_finite() || frame_rate > MAX_FRAME_RATE {
        return Err(over_limit(
            "frame rate",
            frame_rate,
            MAX_FRAME_RATE,
            " frames per second",
        ));
    }
    if !duration.is_finite() || duration > MAX_DURATION_SECONDS {
        return Err(over_limit(
            "duration",
            duration,
            MAX_DURATION_SECONDS,
            " seconds",
        ));
    }
    let work = f64::from(width) * f64::from(height) * f64::from(frame_rate) * duration;
    if !work.is_finite() || work > MAX_DECODE_WORK {
        return Err(over_limit(
            "decode work",
            work,
            MAX_DECODE_WORK,
            " pixels over the whole clip",
        ));
    }
    Ok(())
}

fn over_limit(
    subject: &str,
    stated: impl std::fmt::Display,
    max: impl std::fmt::Display,
    unit: &str,
) -> VideoError {
    VideoError::Unsupported(format!(
        "{subject} is {stated}{unit}, over the runtime limit of {max}{unit}"
    ))
}
