use std::path::Path;
use std::sync::Arc;

#[cfg(any(feature = "wav", feature = "vorbis"))]
use std::borrow::Cow;

#[cfg(any(feature = "wav", feature = "vorbis"))]
use crate::AudioDecoder;
use crate::{AudioClip, AudioClipData, AudioCodec, VoiceSource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use acacia_scripting_core::assets::loaded_asset;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamingDecodeMode {
    DecodeOnPlay,
}

pub const STREAMING_DECODE_MODE: StreamingDecodeMode = StreamingDecodeMode::DecodeOnPlay;

#[derive(Clone, Debug)]
pub(crate) struct ResolvedAudioClip {
    pub(super) data: Arc<[f32]>,
    pub(super) sample_rate: u32,
    pub(super) channels: u16,
    pub(super) source: VoiceSource,
}

pub(crate) fn resolve_audio_clip_handle(handle: u64) -> Result<ResolvedAudioClip, StatusCode> {
    if handle == 0 {
        set_last_error("audio asset handle is empty");
        return Err(StatusCode::InvalidArgument);
    }

    let Some(clip) = loaded_asset::<AudioClip>(handle) else {
        set_last_error("audio asset handle is not a loaded AudioClipAsset");
        return Err(StatusCode::InvalidArgument);
    };

    resolve_audio_clip_asset(&clip)
}

pub(crate) fn resolve_audio_clip_asset(clip: &AudioClip) -> Result<ResolvedAudioClip, StatusCode> {
    if !clip.load_type_matches_data() {
        set_last_error("audio clip load type does not match clip data");
        return Err(StatusCode::InvalidArgument);
    }

    match &clip.data {
        AudioClipData::Buffer(data) => Ok(ResolvedAudioClip {
            data: Arc::clone(data),
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            source: VoiceSource::Buffer,
        }),
        AudioClipData::Streaming {
            path,
            codec,
            encoded,
        } => resolve_streaming_audio_clip(path, *codec, encoded.as_deref()),
    }
}

fn resolve_streaming_audio_clip(
    path: &Path,
    codec: AudioCodec,
    encoded: Option<&[u8]>,
) -> Result<ResolvedAudioClip, StatusCode> {
    match STREAMING_DECODE_MODE {
        StreamingDecodeMode::DecodeOnPlay => {
            resolve_decode_on_play_streaming_audio_clip(path, codec, encoded)
        }
    }
}

// Gated with the decoders: a build with neither never reaches a decode, so
// reading a file it is about to reject would be wasted work.
#[cfg(any(feature = "wav", feature = "vorbis"))]
fn streaming_clip_bytes<'a>(
    path: &Path,
    encoded: Option<&'a [u8]>,
) -> Result<Cow<'a, [u8]>, StatusCode> {
    match encoded {
        Some(encoded) => Ok(Cow::Borrowed(encoded)),
        None => std::fs::read(path).map(Cow::Owned).map_err(|err| {
            set_last_error(&format!(
                "streaming audio clip file '{}' could not be read: {err}",
                path.display()
            ));
            StatusCode::InvalidArgument
        }),
    }
}

fn resolve_decode_on_play_streaming_audio_clip(
    path: &Path,
    codec: AudioCodec,
    encoded: Option<&[u8]>,
) -> Result<ResolvedAudioClip, StatusCode> {
    // Every arm below rejects without decoding when neither decoder is
    // compiled in, so the caller's bytes go unread in that shape.
    #[cfg(not(any(feature = "wav", feature = "vorbis")))]
    let _ = encoded;

    // One arm per codec per shape rather than a catch-all: with both
    // decoders compiled in, a `_` arm would be unreachable, and with neither
    // there would be no arm at all. This stays exhaustive in all four.
    match codec {
        #[cfg(feature = "wav")]
        AudioCodec::Wav => {
            let bytes = streaming_clip_bytes(path, encoded)?;
            decode_streaming_audio_decoder(crate::stream::wav::WavDecoder::new(&bytes), path)
        }
        #[cfg(not(feature = "wav"))]
        AudioCodec::Wav => Err(undecodable_codec("WAV", "wav", path)),
        #[cfg(feature = "vorbis")]
        AudioCodec::Vorbis => {
            let bytes = streaming_clip_bytes(path, encoded)?;
            decode_streaming_audio_decoder(crate::stream::vorbis::VorbisDecoder::new(&bytes), path)
        }
        #[cfg(not(feature = "vorbis"))]
        AudioCodec::Vorbis => Err(undecodable_codec("Vorbis", "vorbis", path)),
    }
}

/// A clip whose codec this build has no decoder for. The clip is well-formed
/// and the tag is understood -- only the decoder was left out -- so the error
/// names the feature that puts it back rather than reporting corrupt data.
#[cfg(not(all(feature = "wav", feature = "vorbis")))]
fn undecodable_codec(codec: &str, feature: &str, path: &Path) -> StatusCode {
    set_last_error(&format!(
        "streaming audio clip file '{}' is {codec}, which this build has no decoder for: \
         rebuild with acacia-audio's `{feature}` feature (`[build.features] audio_{feature} = true`)",
        path.display()
    ));
    StatusCode::InvalidArgument
}

#[cfg(any(feature = "wav", feature = "vorbis"))]
fn decode_streaming_audio_decoder<D>(
    decoder: Result<D, crate::AudioError>,
    path: &Path,
) -> Result<ResolvedAudioClip, StatusCode>
where
    D: AudioDecoder,
{
    let mut decoder = decoder.map_err(|err| {
        set_last_error(&format!(
            "streaming audio clip file '{}' could not be decoded: {err}",
            path.display()
        ));
        StatusCode::InvalidArgument
    })?;
    let sample_rate = decoder.sample_rate();
    let channels = decoder.channels();
    if sample_rate == 0 || channels == 0 {
        set_last_error("streaming audio clip has invalid format metadata");
        return Err(StatusCode::InvalidArgument);
    }

    let channels_usize = channels as usize;
    let mut samples = if let Some(total_frames) = decoder.total_frames() {
        let total_frames_usize = usize::try_from(total_frames).map_err(|_| {
            set_last_error("streaming audio clip is too large to decode");
            StatusCode::InvalidArgument
        })?;
        let total_samples = total_frames
            .checked_mul(channels as u64)
            .and_then(|samples| usize::try_from(samples).ok())
            .ok_or_else(|| {
                set_last_error("streaming audio clip is too large to decode");
                StatusCode::InvalidArgument
            })?;
        let mut output = vec![0.0; total_samples];
        let decoded_frames = decoder.decode(&mut output, total_frames_usize);
        output.truncate(decoded_frames * channels_usize);
        output
    } else {
        let mut output = Vec::new();
        let mut chunk = vec![0.0; 4096 * channels_usize];
        loop {
            let decoded_frames = decoder.decode(&mut chunk, 4096);
            if decoded_frames == 0 {
                break;
            }
            output.extend_from_slice(&chunk[..decoded_frames * channels_usize]);
        }
        output
    };

    samples.shrink_to_fit();
    Ok(ResolvedAudioClip {
        data: Arc::from(samples.into_boxed_slice()),
        sample_rate,
        channels,
        source: VoiceSource::Streaming,
    })
}
