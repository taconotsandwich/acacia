use std::path::Path;
use std::sync::Arc;

use acacia_audio::{AudioClip, AudioClipData, AudioCodec, AudioDecoder, VoiceSource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use crate::ffi::asset::loaded_asset;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamingDecodeMode {
    DecodeOnPlay,
}

pub(crate) const STREAMING_DECODE_MODE: StreamingDecodeMode = StreamingDecodeMode::DecodeOnPlay;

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

fn resolve_decode_on_play_streaming_audio_clip(
    path: &Path,
    codec: AudioCodec,
    encoded: Option<&[u8]>,
) -> Result<ResolvedAudioClip, StatusCode> {
    let owned_bytes;
    let bytes = if let Some(encoded) = encoded {
        encoded
    } else {
        owned_bytes = std::fs::read(path).map_err(|err| {
            set_last_error(&format!(
                "streaming audio clip file '{}' could not be read: {err}",
                path.display()
            ));
            StatusCode::InvalidArgument
        })?;
        &owned_bytes
    };

    match codec {
        AudioCodec::Wav => {
            decode_streaming_audio_decoder(acacia_audio::stream::wav::WavDecoder::new(&bytes), path)
        }
        AudioCodec::Vorbis => decode_streaming_audio_decoder(
            acacia_audio::stream::vorbis::VorbisDecoder::new(&bytes),
            path,
        ),
    }
}

fn decode_streaming_audio_decoder<D>(
    decoder: Result<D, acacia_audio::AudioError>,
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
