//! FFmpeg, for the editor and the importer only.
//!
//! The player decodes one profile -- AV1 and Opus -- with `acacia-video`'s own
//! backends, and links nothing copyleft. What still needs FFmpeg is the work
//! that runs against whatever a person dropped into a project: probe it,
//! validate it, and pull a poster frame out of it, so the editor can say what
//! a file is and whether it can be imported at all.
//!
//! Keeping that in a separate crate is what makes the claim checkable rather
//! than intended. Nothing a game ships depends on this crate, so no game
//! inherits FFmpeg's licence terms or the patent questions of the codecs it
//! carries, and `just deps copyleft` fails if that ever stops being true.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use acacia_video::{
    DecodeInterrupt, FileSource, MemorySource, VideoDecoder, VideoError, VideoFrame, VideoMetadata,
    VideoSource,
};
use ffmpeg_next as ff;

mod decoder;

pub use decoder::{FfmpegDecoder, SourceInspection, SourceVideoProfile};

use decoder::FfmpegSource;

mod transcode;

pub use transcode::{
    PROFILE_VERSION, SerializedVideoEncoder, TranscodeOptions, TranscodeReport, transcode,
    transcode_path,
};

pub(crate) fn check_deadline(
    deadline: Option<Instant>,
    interrupt: Option<&dyn DecodeInterrupt>,
) -> Result<(), VideoError> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline)
        || interrupt.is_some_and(DecodeInterrupt::is_interrupted)
    {
        Err(VideoError::Interrupted)
    } else {
        Ok(())
    }
}

pub(crate) fn stream_error(kind: &str, index: usize, error: VideoError) -> VideoError {
    match error {
        VideoError::Decode(message) => {
            VideoError::Decode(format!("{kind} stream {index}: {message}"))
        }
        VideoError::Unsupported(message) => {
            VideoError::Unsupported(format!("{kind} stream {index}: {message}"))
        }
        error => error,
    }
}

pub(crate) fn input_decoder_open_error(
    kind: &str,
    index: usize,
    codec: ff::codec::Id,
    operation: &str,
    error: ff::Error,
) -> VideoError {
    match error {
        ff::Error::DecoderNotFound => VideoError::Unsupported(format!(
            "{kind} stream {index}: no decoder for {} is available in this FFmpeg build",
            codec.name()
        )),
        error => VideoError::Decode(format!("{kind} stream {index}: {operation}: {error}")),
    }
}

/// Read a container's metadata without decoding all of it.
pub fn probe(bytes: &[u8]) -> Result<VideoMetadata, VideoError> {
    Ok(VideoMetadata::from_decoder(&open(
        MemorySource::new(bytes),
        false,
    )?))
}

/// Probe a filesystem source without copying the complete container.
pub fn probe_path(path: &Path) -> Result<VideoMetadata, VideoError> {
    Ok(VideoMetadata::from_decoder(&open(
        FileSource::open(path)?,
        false,
    )?))
}

/// Read what a container states about itself, opening no codec at all.
///
/// The step before [`validate`]: a header claiming 100000x100000 is a header
/// the decoder would allocate for, so the importer judges the claim first and
/// decodes second. [`probe`] cannot answer this -- it opens a video decoder,
/// which is an `avcodec_open2` and a thread pool, and then a scaler sized by
/// the very dimensions in question.
pub fn inspect(bytes: &[u8]) -> Result<SourceInspection, VideoError> {
    inspect_source(MemorySource::new(bytes))
}

/// Inspect a filesystem source without first reading it into a second buffer.
pub fn inspect_path(path: &Path) -> Result<SourceInspection, VideoError> {
    inspect_source(FileSource::open(path)?)
}

/// Open the selected importer decoder and report its source pixel layout.
///
/// Call this only after [`inspect_path`] and the caller's source limits. It
/// opens codec state, unlike header inspection, so an unbounded declared size
/// must never reach it.
pub fn inspect_video_profile_path(path: &Path) -> Result<SourceVideoProfile, VideoError> {
    inspect_video_profile_source(FileSource::open(path)?)
}

/// Decode every video and audio packet, discarding frame output after
/// validation. The importer runs this before preserving a source.
pub fn validate(bytes: &[u8]) -> Result<VideoMetadata, VideoError> {
    validate_with_deadline(bytes, None)
}

/// Validate raw container bytes, stopping between packets once `deadline` has passed.
pub fn validate_with_deadline(
    bytes: &[u8],
    deadline: Option<Instant>,
) -> Result<VideoMetadata, VideoError> {
    validate_source(MemorySource::new(bytes), deadline)
}

/// Validate a filesystem source without first reading it into a second buffer.
pub fn validate_path(path: &Path) -> Result<VideoMetadata, VideoError> {
    validate_path_with_deadline(path, None)
}

/// Validate a filesystem source, stopping between packets once `deadline` has passed.
pub fn validate_path_with_deadline(
    path: &Path,
    deadline: Option<Instant>,
) -> Result<VideoMetadata, VideoError> {
    validate_source(FileSource::open(path)?, deadline)
}

/// Decode only the first frame from raw container bytes.
pub fn poster_frame_from_bytes(bytes: &[u8]) -> Result<VideoFrame, VideoError> {
    poster_frame_from_source(MemorySource::new(bytes))
}

/// Decode only the first frame from a filesystem source without copying it.
pub fn poster_frame_from_path(path: &Path) -> Result<VideoFrame, VideoError> {
    poster_frame_from_source(FileSource::open(path)?)
}

fn inspect_source(source: Arc<dyn VideoSource>) -> Result<SourceInspection, VideoError> {
    // Same refusal, for the same reason, as `open` below.
    if source.size() == 0 {
        return Err(VideoError::Empty);
    }
    decoder::inspect(FfmpegSource::new(source)?)
}

fn inspect_video_profile_source(
    source: Arc<dyn VideoSource>,
) -> Result<SourceVideoProfile, VideoError> {
    if source.size() == 0 {
        return Err(VideoError::Empty);
    }
    decoder::inspect_profile(FfmpegSource::new(source)?)
}

fn validate_source(
    source: Arc<dyn VideoSource>,
    deadline: Option<Instant>,
) -> Result<VideoMetadata, VideoError> {
    let mut decoder = open_with_deadline(source, true, deadline)?;
    let mut metadata = VideoMetadata::from_decoder(&decoder);
    let mut frame_count = 0;
    while decoder.next_frame()?.is_some() {
        frame_count += 1;
    }
    // Validation has already paid to decode the whole track, so its count can
    // be exact even when a container such as Matroska does not state one.
    metadata.frame_count = Some(frame_count);
    Ok(metadata)
}

fn poster_frame_from_source(source: Arc<dyn VideoSource>) -> Result<VideoFrame, VideoError> {
    open(source, false)?.next_frame()?.ok_or(VideoError::Empty)
}

/// Open FFmpeg directly rather than through the engine's registry.
///
/// The registry answers "which of our backends plays this?", and every one of
/// them declines anything outside the canonical profile. These paths exist to
/// ask a different question about media that is not yet canonical, so they go
/// straight to the decoder that opens almost everything.
fn open(source: Arc<dyn VideoSource>, validate_audio: bool) -> Result<FfmpegDecoder, VideoError> {
    open_with_deadline(source, validate_audio, None)
}

fn open_with_deadline(
    source: Arc<dyn VideoSource>,
    validate_audio: bool,
    deadline: Option<Instant>,
) -> Result<FfmpegDecoder, VideoError> {
    // A source with nothing in it reaches FFmpeg as a container it cannot
    // identify, and the error it returns for that names a probe score rather
    // than the file. `FileSource::open` already refuses a zero-byte file as
    // `Empty`, so answering the same way here is what makes a byte slice and a
    // path give one answer instead of two wordings of the same fact.
    if source.size() == 0 {
        return Err(VideoError::Empty);
    }
    check_deadline(deadline, None)?;
    FfmpegDecoder::from_source(FfmpegSource::new(source)?, validate_audio, deadline)
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
