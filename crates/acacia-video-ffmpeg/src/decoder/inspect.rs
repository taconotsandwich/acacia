//! What a container states about itself, read from its headers alone.
//!
//! The importer has to judge a source before it decodes one packet of it: a
//! header claiming 100000x100000 is a header the decoder would allocate for.
//! So this path opens the demuxer and stops there -- no codec context, no
//! scaler, no audio decoder -- and reports the numbers the container states.
//!
//! [`super::FfmpegDecoder`] reads the same video-stream facts through
//! [`read_video_stream`], so the two cannot come to disagree about a clip's
//! rate, duration, or geometry. What the decoder adds is everything that
//! requires a codec to be open.

use std::sync::Arc;

use ffmpeg_next as ff;

use acacia_video::{
    DisplayGeometry, FrameTimeline, VideoAudioCodec, VideoAudioMetadata, VideoCodec,
    VideoContainer, VideoError,
};

use super::source::{init_ffmpeg, FfmpegSource};
use super::{geometry, DEFAULT_FRAME_RATE};

/// Everything the container states about its video track, read without opening
/// a codec.
pub(crate) struct VideoStreamFacts {
    pub(crate) index: usize,
    /// The demuxer's own codec name, mapped by the caller that needs it.
    pub(crate) codec: String,
    pub(crate) tb_num: i32,
    pub(crate) tb_den: i32,
    pub(crate) frame_rate: f32,
    pub(crate) frame_count: Option<usize>,
    pub(crate) geometry: DisplayGeometry,
    /// Where the track's first frame sits on the container's timeline.
    pub(crate) start_seconds: f64,
    /// The clip's length after the engine's timing policy has been applied.
    pub(crate) duration: f64,
    pub(crate) timeline: FrameTimeline,
}

/// Read the best video stream's stated facts, and hand back its parameters so
/// a caller that wants a decoder does not have to find the stream twice.
pub(crate) fn read_video_stream(
    ictx: &ff::format::context::Input,
) -> Result<(VideoStreamFacts, ff::codec::Parameters), VideoError> {
    let container_secs = ictx.duration() as f64 / 1_000_000.0;

    let stream = ictx
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| VideoError::Unsupported("no video stream".into()))?;
    let params = stream.parameters();
    let codec = params.id().name().to_string();
    let tb = stream.time_base();
    let (tb_num, tb_den) = (tb.numerator(), tb.denominator());
    let start_pts = if stream.start_time() == ff::ffi::AV_NOPTS_VALUE {
        0
    } else {
        stream.start_time()
    };
    let afr = stream.avg_frame_rate();
    let frame_rate = if afr.denominator() == 0 {
        DEFAULT_FRAME_RATE
    } else {
        let rate = afr.numerator() as f32 / afr.denominator() as f32;
        if !rate.is_finite() || rate <= 0.0 {
            DEFAULT_FRAME_RATE
        } else {
            rate
        }
    };
    let stream_frames = stream.frames();
    let stream_duration = stream.duration();
    let geometry = geometry::stream_geometry(&stream);

    let stream_secs = if stream_duration > 0 && tb_den != 0 {
        stream_duration as f64 * tb_num as f64 / tb_den as f64
    } else {
        0.0
    };
    let frame_count = (stream_frames > 0)
        .then(|| usize::try_from(stream_frames).ok())
        .flatten();
    // Container first: a clip is as long as its longest track, which is what
    // the engine's own backend reports too.
    let stated = if container_secs.is_finite() && container_secs > 0.0 {
        container_secs
    } else if stream_secs.is_finite() && stream_secs > 0.0 {
        stream_secs
    } else {
        frame_count.map_or(0.0, |count| count as f64 / f64::from(frame_rate))
    };
    let start_seconds = if tb_den == 0 {
        0.0
    } else {
        start_pts as f64 * tb_num as f64 / tb_den as f64
    };
    let timeline = FrameTimeline::new(frame_rate, start_seconds);
    let duration = timeline.track_duration(stated);

    Ok((
        VideoStreamFacts {
            index: stream.index(),
            codec,
            tb_num,
            tb_den,
            frame_rate,
            frame_count,
            geometry,
            start_seconds,
            duration,
            timeline,
        },
        params,
    ))
}

/// What a container claims, before anything has been decoded from it.
///
/// Every field is a *statement*, not a measurement: a header saying 4096x2160
/// gets reported as 4096x2160 whether or not a single frame that size exists.
/// That is the point -- what a limit has to be judged against is what a decoder
/// would size itself for.
/// Not `#[non_exhaustive]`: this crate is the editor's and the importer's, not
/// the engine's frozen surface, and every reader of an inspection is in this
/// workspace. A field added later is a compile error at each of them, which is
/// the report worth having.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInspection {
    pub codec: VideoCodec,
    pub container: VideoContainer,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f32,
    /// The demuxer's stated picture count, when the container carries one.
    pub frame_count: Option<usize>,
    pub duration: f64,
    /// The best audio track, when the container has one.
    pub audio: Option<VideoAudioMetadata>,
    /// Every stream the container carries, video and audio included, and also
    /// the subtitle, data, and attachment streams nothing here decodes.
    pub streams: usize,
    /// The container's tag payload: its own metadata dictionary plus each
    /// stream's, counted as the bytes of every key and value.
    ///
    /// This bounds what is *imported* rather than what is parsed --
    /// `avformat_open_input` has already read the dictionaries by the time
    /// they can be counted. Bounding the parse is the `probesize` and
    /// `max_streams` AVOption lever, which is deliberately left alone: it
    /// would change what FFmpeg reports about ordinary files as well.
    pub metadata_bytes: u64,
}

/// Pixel layout stated by an opened importer decoder after source limits pass.
///
/// Codec, container, and soundtrack remain in [`SourceInspection`]. This
/// separate pass exists because opening a codec before checking a source's
/// declared dimensions would let an untrusted header size decoder state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceVideoProfile {
    pixel_format: String,
}

impl SourceVideoProfile {
    /// FFmpeg's stable name for the decoded component layout and precision.
    pub fn pixel_format(&self) -> &str {
        &self.pixel_format
    }

    /// Whether the source already uses the transcoder's 8-bit 4:2:0 layout.
    pub fn is_canonical(&self) -> bool {
        self.pixel_format == "yuv420p"
    }
}

impl SourceInspection {
    /// Total pixels in one frame, as stated.
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// Pixels a full decode of this source would have to produce.
    ///
    /// Duration times rate times pixels: the whole cost of the pass the
    /// importer is about to run, in the container's own stated units, checkable
    /// before any of it starts.
    pub fn decode_work(&self) -> f64 {
        self.duration * f64::from(self.frame_rate) * self.pixels() as f64
    }
}

/// Open the demuxer, read the headers, and close it again.
pub(crate) fn inspect(source: Arc<FfmpegSource>) -> Result<SourceInspection, VideoError> {
    init_ffmpeg()?;

    let ictx = ff::format::input(source.file_path())
        .map_err(|e| VideoError::Decode(format!("open input (inspect): {e}")))?;
    let container = VideoContainer::from_backend_name(ictx.format().name());
    let streams = ictx.streams().count();
    let metadata_bytes = metadata_bytes(&ictx);
    let audio = stated_audio(&ictx);

    let (facts, params) = read_video_stream(&ictx).map_err(|error| match error {
        VideoError::Unsupported(message) if message == "no video stream" => {
            let detail = audio.as_ref().map_or_else(
                || format!("{container} container has no video stream"),
                |audio| {
                    format!(
                        "{container} container carries {} audio but no video stream",
                        audio.codec
                    )
                },
            );
            VideoError::Unsupported(detail)
        }
        error => error,
    })?;
    let (width, height) = stated_dimensions(&params);

    Ok(SourceInspection {
        codec: VideoCodec::from_backend_name(&facts.codec),
        container,
        width,
        height,
        frame_rate: facts.frame_rate,
        frame_count: facts.frame_count,
        duration: facts.duration,
        audio,
        streams,
        metadata_bytes,
    })
}

/// Open only the selected video codec and report its source pixel layout.
pub(crate) fn inspect_profile(source: Arc<FfmpegSource>) -> Result<SourceVideoProfile, VideoError> {
    init_ffmpeg()?;
    let input = ff::format::input(source.file_path())
        .map_err(|error| VideoError::Decode(format!("open input (profile): {error}")))?;
    let stream = input
        .streams()
        .best(ff::media::Type::Video)
        .ok_or_else(|| VideoError::Unsupported("no video stream".into()))?;
    let index = stream.index();
    let parameters = stream.parameters();
    let codec = parameters.id();
    let decoder = ff::codec::context::Context::from_parameters(parameters)
        .and_then(|context| context.decoder().video())
        .map_err(|error| {
            crate::input_decoder_open_error("video", index, codec, "open profile decoder", error)
        })?;
    let pixel_format = decoder
        .format()
        .descriptor()
        .map(|descriptor| descriptor.name().to_owned())
        .ok_or_else(|| VideoError::Unsupported("video pixel format is not stated".into()))?;
    Ok(SourceVideoProfile { pixel_format })
}

/// The picture size a stream's header states.
///
/// Read out of `AVCodecParameters` because that is the only way to learn it
/// without opening a codec: `ffmpeg-next`'s typed accessors all go through
/// `Decoder::video()`, which is an `avcodec_open2` -- codec state and a thread
/// pool, sized by the very numbers being checked.
fn stated_dimensions(params: &ff::codec::Parameters) -> (u32, u32) {
    // SAFETY: `as_ptr` hands back the `AVCodecParameters` this `Parameters`
    // owns or keeps alive through its owner handle, so it is non-null for the
    // whole of the borrow. The fields read are plain integers filled in by
    // `avformat_find_stream_info`; nothing is written and no pointer inside
    // the struct is followed.
    let (width, height) = unsafe {
        let raw = &*params.as_ptr();
        (raw.width, raw.height)
    };
    (width.max(0) as u32, height.max(0) as u32)
}

/// The best audio track's stated codec, rate, and channel count.
///
/// `decoder::audio::probe_audio_metadata` answers the same question by opening
/// an audio decoder and reading it back; these are the numbers
/// `avcodec_parameters_to_context` would copy into it, so the answers agree and
/// this one costs no codec. A container with no audio track, or one stating
/// nothing usable, reports `None` rather than an error: an inspection describes
/// a source, and refusing is the caller's job.
fn stated_audio(ictx: &ff::format::context::Input) -> Option<VideoAudioMetadata> {
    let stream = ictx.streams().best(ff::media::Type::Audio)?;
    let params = stream.parameters();
    let codec = VideoAudioCodec::from_backend_name(params.id().name());
    // SAFETY: as in `stated_dimensions` -- a non-null `AVCodecParameters`
    // borrowed for the length of the call, read for plain integers only.
    let (sample_rate, channels) = unsafe {
        let raw = &*params.as_ptr();
        (raw.sample_rate, raw.ch_layout.nb_channels)
    };
    if sample_rate <= 0 || channels <= 0 {
        return None;
    }
    Some(VideoAudioMetadata {
        codec,
        sample_rate: sample_rate as u32,
        channels: u16::try_from(channels).unwrap_or(u16::MAX),
    })
}

/// The container's own tags plus every stream's, in bytes of key and value.
fn metadata_bytes(ictx: &ff::format::context::Input) -> u64 {
    let mut total = dictionary_bytes(&ictx.metadata());
    for stream in ictx.streams() {
        total = total.saturating_add(dictionary_bytes(&stream.metadata()));
    }
    total
}

fn dictionary_bytes(dictionary: &ff::DictionaryRef<'_>) -> u64 {
    dictionary.iter().fold(0u64, |total, (key, value)| {
        total.saturating_add((key.len() + value.len()) as u64)
    })
}
