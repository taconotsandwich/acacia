use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_FLAC, CODEC_ID_MP3, CODEC_ID_OPUS, CODEC_ID_VORBIS,
};
use symphonia::core::codecs::video::well_known::{
    CODEC_ID_AV1, CODEC_ID_H264, CODEC_ID_HEVC, CODEC_ID_VP8, CODEC_ID_VP9,
};
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::units::TimeBase;

use super::{isomp4, seconds};
use crate::decode::limits;
use crate::decode::{DisplayGeometry, InterruptFlag, VideoAudioMetadata, VideoError};
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use crate::source::VideoSource;

/// The video track a demuxer found, described without opening the codec.
#[derive(Clone, Debug)]
pub struct VideoTrack {
    /// The container's numeric track identifier.
    pub id: u32,
    /// The codec named by the container reader.
    ///
    /// Some readers cannot identify every codec they can packetize, so
    /// [`VideoCodec::Other`] does not by itself mean the track is undecodable.
    pub codec: VideoCodec,
    /// The coded picture width in pixels, or zero when the container omits it.
    pub width: u32,
    /// The coded picture height in pixels, or zero when the container omits it.
    pub height: u32,
    /// Codec configuration records, with each record in its own byte vector.
    ///
    /// A container may provide more than one, so the records are neither
    /// concatenated nor reduced to the first. AV1 normally provides one
    /// `AV1CodecConfigurationRecord`, stored as `av1C` in MP4 and
    /// `CodecPrivate` in Matroska.
    pub codec_configurations: Vec<Vec<u8>>,
    /// Track-wide display transformation stated by the container.
    pub geometry: DisplayGeometry,
    /// Seconds per timestamp tick, or `None` when the container states none.
    pub time_base: Option<TimeBase>,
    /// Track length in timebase ticks, where the container states one.
    pub duration_ticks: Option<u64>,
}

/// The audio track a demuxer found, if there is one.
#[derive(Clone, Debug)]
pub struct AudioTrack {
    /// The container's numeric track identifier.
    #[cfg(feature = "audio")]
    pub id: u32,
    /// Codec, sample rate, and channel count available without decoding.
    pub metadata: VideoAudioMetadata,
    /// The codec's private setup bytes -- `OpusHead` for the canonical
    /// profile, which is where the pre-skip lives. Symphonia leaves the
    /// track's `delay` empty for Matroska, so this is the only place the
    /// encoder's priming sample count is stated.
    #[cfg(feature = "audio")]
    pub extra_data: Option<Vec<u8>>,
    /// Seconds per timestamp tick, or `None` when the container states none.
    #[cfg(feature = "audio")]
    pub time_base: Option<TimeBase>,
}

pub(super) fn video_track(
    reader: &dyn FormatReader,
    source: &dyn VideoSource,
    container: &VideoContainer,
    interrupt: &InterruptFlag,
    geometry: DisplayGeometry,
) -> Result<VideoTrack, VideoError> {
    let track = reader
        .tracks()
        .iter()
        .find(|track| track.track_type() == Some(TrackType::Video))
        .ok_or_else(|| VideoError::Unsupported("container has no video track".into()))?;

    let Some(CodecParameters::Video(params)) = track.codec_params.as_ref() else {
        return Err(VideoError::Unsupported(
            "container states no codec for its video track".into(),
        ));
    };

    let mut codec_configurations = params
        .extra_data
        .iter()
        .map(|extra| extra.data.to_vec())
        .collect::<Vec<_>>();
    if matches!(container, VideoContainer::Mp4) {
        for configuration in isomp4::av1_configurations(source, track.id, interrupt) {
            if !codec_configurations.contains(&configuration) {
                codec_configurations.push(configuration);
            }
        }
    }

    Ok(VideoTrack {
        id: track.id,
        codec: video_codec(params.codec),
        width: u32::from(params.width.unwrap_or(0)),
        height: u32::from(params.height.unwrap_or(0)),
        codec_configurations,
        geometry,
        time_base: track.time_base,
        duration_ticks: track.duration.map(|duration| duration.get()),
    })
}

pub(super) fn audio_track(reader: &dyn FormatReader) -> Option<AudioTrack> {
    let track = reader
        .tracks()
        .iter()
        .find(|track| track.track_type() == Some(TrackType::Audio))?;
    let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() else {
        return None;
    };
    Some(AudioTrack {
        #[cfg(feature = "audio")]
        id: track.id,
        #[cfg(feature = "audio")]
        extra_data: params.extra_data.as_ref().map(|data| data.to_vec()),
        #[cfg(feature = "audio")]
        time_base: track.time_base,
        metadata: VideoAudioMetadata {
            codec: audio_codec(params.codec),
            sample_rate: params.sample_rate.unwrap_or(0),
            channels: params
                .channels
                .as_ref()
                .and_then(|channels| u16::try_from(channels.count()).ok())
                .unwrap_or(0),
        },
    })
}

pub(super) fn validate_reader_limits(reader: &dyn FormatReader) -> Result<(), VideoError> {
    limits::validate_stream_count(reader.tracks().len())?;
    for track in reader.tracks() {
        match track.codec_params.as_ref() {
            Some(CodecParameters::Video(params)) => limits::validate_dimensions(
                u32::from(params.width.unwrap_or(0)),
                u32::from(params.height.unwrap_or(0)),
            )?,
            Some(CodecParameters::Audio(params)) => limits::validate_audio(
                params
                    .channels
                    .as_ref()
                    .map_or(0, symphonia::core::audio::Channels::count),
                params.sample_rate.unwrap_or(0),
            )?,
            _ => {}
        }
    }
    Ok(())
}

/// Map Symphonia's codec id onto the engine's vocabulary.
///
/// Symphonia reports an unrecognised codec as the null id rather than as an
/// error, and its MP4 reader does not yet identify AV1, so an unknown id here
/// means "this demuxer could not name it" rather than "this file is not AV1".
/// The decoder finds out for certain by decoding, which is why nothing rejects
/// a clip on this value alone.
fn video_codec(codec: symphonia::core::codecs::video::VideoCodecId) -> VideoCodec {
    match codec {
        CODEC_ID_AV1 => VideoCodec::Av1,
        CODEC_ID_H264 => VideoCodec::H264,
        CODEC_ID_HEVC => VideoCodec::Hevc,
        CODEC_ID_VP8 => VideoCodec::Vp8,
        CODEC_ID_VP9 => VideoCodec::Vp9,
        other => VideoCodec::Other(format!("symphonia-video-{other:?}")),
    }
}

fn audio_codec(codec: symphonia::core::codecs::audio::AudioCodecId) -> VideoAudioCodec {
    match codec {
        CODEC_ID_OPUS => VideoAudioCodec::Opus,
        CODEC_ID_AAC => VideoAudioCodec::Aac,
        CODEC_ID_VORBIS => VideoAudioCodec::Vorbis,
        CODEC_ID_MP3 => VideoAudioCodec::Mp3,
        CODEC_ID_FLAC => VideoAudioCodec::Flac,
        other => VideoAudioCodec::Other(format!("symphonia-audio-{other:?}")),
    }
}

/// The stream's length in seconds, preferring what the container states.
///
/// The container's own duration spans every track, so a clip whose audio
/// outlasts its picture reports the length a viewer experiences rather than
/// stopping when the last frame decodes. The video track answers only where
/// the container states nothing, which is the ordinary Matroska case.
///
/// The order matters beyond taste: the FFmpeg backend reads the same two
/// numbers, and a conformance run finding the two backends disagreeing about a
/// clip's length would be reporting a difference in preference rather than in
/// decoding.
pub(super) fn duration_of(reader: &dyn FormatReader, video: &VideoTrack) -> Option<f64> {
    let info = reader.media_info();
    let container = info
        .time_base
        .zip(info.duration)
        .map(|(base, duration)| seconds(base, duration.get() as i64))
        .filter(|duration| *duration > 0.0);
    container.or_else(|| {
        video
            .time_base
            .zip(video.duration_ticks)
            .map(|(base, ticks)| seconds(base, ticks as i64))
    })
}
