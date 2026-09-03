//! Re-encoding author media into the one profile the engine plays.
//!
//! The player carries a single decoder -- AV1 video and Opus audio in a
//! Matroska container -- so everything else a person drops into a project has
//! to become that here, at import, or not be importable at all. This is what
//! buys the engine its one decoder: without it the runtime would face whatever
//! a camera, a phone, or an editing suite happened to write.
//!
//! **The profile is a version, not a preference.** [`PROFILE_VERSION`] travels
//! in the import output's identity, so raising it re-imports every video in a
//! project rather than leaving old artifacts that no longer match what the
//! engine expects.
//!
//! **Encoder choice is discovered rather than configured.** Which AV1 encoders
//! an FFmpeg build carries is a property of that build, so the candidates are
//! tried in order and the first one that opens is used. The name that won is
//! reported, because two hosts producing different bytes for one source is
//! worth being able to see.
//!
//! **Decoder order is load-bearing.** Two FFmpeg decoders decoding at once
//! corrupt each other in this build, so the soundtrack is decoded in full
//! before the first picture. That costs a second read of the source and holds
//! the encoded soundtrack in the muxer's queue. The matching note in
//! `decoder.rs` records the same hazard in the editor decoder.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ffmpeg_next as ff;

use acacia_video::{DecodeInterrupt, VideoError, VideoSource};

use crate::decoder::FfmpegSource;

mod audio;
mod encoder_lifecycle;
mod video;

use audio::AudioLeg;
pub use encoder_lifecycle::SerializedVideoEncoder;
use video::VideoPlan;

/// The container the engine's demuxer reads.
pub(crate) const CONTAINER: &str = "webm";

/// The shape of the artifact this produces, carried in import identity.
///
/// Raise it when the output bytes would differ for a source that has not
/// changed: a new encoder in the candidate list, a different pixel format, a
/// changed sample rate. An importer that did not would leave a project holding
/// artifacts from a profile the engine no longer describes.
pub const PROFILE_VERSION: u32 = acacia_video::CANONICAL_VIDEO_ARTIFACT_V1;

/// What an import may ask of the transcoder.
///
/// Deliberately small. Everything here is a decision an author makes about
/// *their* media; the profile itself -- AV1, Opus, Matroska, 4:2:0, 48 kHz --
/// is not negotiable, because the player has one decoder.
pub struct TranscodeOptions<'progress> {
    /// Ceiling on the output's width. The picture is scaled to fit, keeping
    /// its shape; a source already inside the ceiling is not resized.
    pub max_width: u32,
    /// Ceiling on the output's height, applied the same way.
    pub max_height: u32,
    /// Whether the source's soundtrack is carried over.
    pub keep_audio: bool,
    /// When the run must have finished by, if the caller bounds it.
    pub deadline: Option<Instant>,
    /// Supplies cooperative cancellation for a run already in progress.
    ///
    /// Cancellation and deadline expiry both produce [`VideoError::Interrupted`]
    /// because each means the current media work was asked to stop.
    pub interrupt: Option<&'progress dyn DecodeInterrupt>,
    /// Receives the cumulative number of picture frames written so far.
    ///
    /// A callback keeps this media crate concerned with frame counts while
    /// the caller decides how those counts cross its import boundary.
    pub frame_progress: Option<&'progress mut dyn FnMut(u64)>,
}

impl Default for TranscodeOptions<'_> {
    fn default() -> Self {
        Self {
            max_width: u32::MAX,
            max_height: u32::MAX,
            keep_audio: true,
            deadline: None,
            interrupt: None,
            frame_progress: None,
        }
    }
}

/// What a transcode actually did, as opposed to what it was asked for.
///
/// The encoder names are here because they are the part of the answer this
/// crate does not choose: an FFmpeg build with no SVT-AV1 produces different
/// bytes from one that has it, and a report that did not say which ran would
/// make that difference invisible.
#[derive(Clone, Debug, PartialEq)]
pub struct TranscodeReport {
    pub video_encoder: String,
    /// `None` when the source had no soundtrack, or the import asked for none.
    pub audio_encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frames: u64,
    /// Samples per channel written to the output, zero when there is no audio.
    pub audio_samples: u64,
}

/// Transcode a filesystem source into `output`, which is created or replaced.
pub fn transcode_path(
    source: &Path,
    output: &Path,
    options: &mut TranscodeOptions<'_>,
) -> Result<TranscodeReport, VideoError> {
    transcode_source(acacia_video::FileSource::open(source)?, output, options)
}

/// Transcode raw container bytes into `output`.
pub fn transcode(
    bytes: &[u8],
    output: &Path,
    options: &mut TranscodeOptions<'_>,
) -> Result<TranscodeReport, VideoError> {
    transcode_source(acacia_video::MemorySource::new(bytes), output, options)
}

fn transcode_source(
    source: Arc<dyn VideoSource>,
    output: &Path,
    options: &mut TranscodeOptions<'_>,
) -> Result<TranscodeReport, VideoError> {
    // The same refusal the other entry points give an empty source, for the
    // same reason: FFmpeg answers it with a probe score rather than a fact
    // about the file.
    if source.size() == 0 {
        return Err(VideoError::Empty);
    }
    run(FfmpegSource::new(source)?, output, options)
}

fn run(
    source: Arc<FfmpegSource>,
    output: &Path,
    options: &mut TranscodeOptions<'_>,
) -> Result<TranscodeReport, VideoError> {
    crate::check_deadline(options.deadline, options.interrupt)?;
    let mut input = ff::format::input(source.file_path())
        .map_err(|e| VideoError::Decode(format!("open input (transcode): {e}")))?;
    let mut muxer = ff::format::output_as(output, CONTAINER)
        .map_err(|e| VideoError::Decode(format!("open output (transcode): {e}")))?;
    // Matroska carries codec configuration in its own headers rather than in
    // the packets, so the encoders have to be told to emit it out of band.
    let global_header = muxer
        .format()
        .flags()
        .contains(ff::format::flag::Flags::GLOBAL_HEADER);

    let mut plan = VideoPlan::new(&input, &mut muxer, options, global_header)?;
    let mut audio = if options.keep_audio {
        AudioLeg::new(&input, &mut muxer, global_header)?
    } else {
        None
    };

    let mut settings = ff::Dictionary::new();
    // The audio pass runs before any picture packet can release it from the
    // muxer's interleave queue. FFmpeg normally force-flushes at ten seconds
    // of skew, which would put the soundtrack in one run ahead of the picture;
    // zero disables that. The cost is holding the encoded soundtrack in memory
    // for the clip's length -- roughly 12 KB per second at this Opus profile --
    // and `acacia-import/src/video_limits.rs` bounds imports with its duration
    // ceiling.
    settings.set("max_interleave_delta", "0");
    muxer
        .write_header_with(settings)
        .map_err(|e| VideoError::Decode(format!("write header: {e}")))?;

    // The muxer picks its own time base during `write_header`, so the legs can
    // only learn where to rescale their packets to after it has run.
    plan.bind_output(&muxer);
    if let Some(audio) = audio.as_mut() {
        audio.bind_output(&muxer);
    }

    let audio_summary = if let Some(mut audio) = audio {
        let input_index = audio.input_index();
        for (stream, packet) in input.packets() {
            crate::check_deadline(options.deadline, options.interrupt)?;
            if stream.index() == input_index {
                audio.push(&packet, &mut muxer)?;
            }
        }
        crate::check_deadline(options.deadline, options.interrupt)?;
        let summary = audio.finish(&mut muxer)?;
        input = ff::format::input(source.file_path())
            .map_err(|e| VideoError::Decode(format!("reopen input (transcode): {e}")))?;
        Some(summary)
    } else {
        None
    };

    let mut video = plan.begin(&input)?;
    for (stream, packet) in input.packets() {
        crate::check_deadline(options.deadline, options.interrupt)?;
        if stream.index() == video.input_index() {
            let frames_before_packet = video.frames();
            video.push(&packet, &mut muxer)?;
            report_frames(
                &mut options.frame_progress,
                frames_before_packet,
                video.frames(),
            );
        }
    }
    crate::check_deadline(options.deadline, options.interrupt)?;

    let frames_before_finish = video.frames();
    video.finish(&mut muxer)?;
    report_frames(
        &mut options.frame_progress,
        frames_before_finish,
        video.frames(),
    );
    crate::check_deadline(options.deadline, options.interrupt)?;
    muxer
        .write_trailer()
        .map_err(|e| VideoError::Decode(format!("write trailer: {e}")))?;

    let (audio_encoder, audio_samples) = match audio_summary {
        Some(summary) => (Some(summary.encoder), summary.samples),
        None => (None, 0),
    };
    Ok(TranscodeReport {
        video_encoder: video.encoder_name().to_string(),
        audio_encoder,
        width: video.width(),
        height: video.height(),
        frames: video.frames(),
        audio_samples,
    })
}

fn report_frames(callback: &mut Option<&mut dyn FnMut(u64)>, previous: u64, completed: u64) {
    let Some(callback) = callback.as_deref_mut() else {
        return;
    };
    let mut next = previous;
    while next < completed {
        next += 1;
        callback(next);
    }
}

/// The output size for a source of `width` by `height`.
///
/// Scaling is by area rather than by axis: a ceiling on one dimension moves
/// the other with it, so the picture keeps its shape and a limit on width
/// cannot silently stretch a clip. A source already inside both ceilings is
/// left at its own size -- upscaling to a ceiling would invent detail and cost
/// bitrate for it.
pub(crate) fn fit(width: u32, height: u32, options: &TranscodeOptions<'_>) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (width, height);
    }
    let (mut width, mut height) = (u64::from(width), u64::from(height));
    let max_width = u64::from(options.max_width);
    let max_height = u64::from(options.max_height);
    if width > max_width {
        height = (height * max_width / width).max(1);
        width = max_width;
    }
    if height > max_height {
        width = (width * max_height / height).max(1);
        height = max_height;
    }
    (even(width), even(height))
}

/// AV1 codes in 4:2:0, so each chroma sample covers two luma samples on each
/// axis and an odd dimension has no whole chroma plane to describe it. Every
/// encoder in the candidate list refuses one, so the rounding happens here
/// rather than as three different error messages.
fn even(value: u64) -> u32 {
    let value = u32::try_from(value.max(2)).unwrap_or(u32::MAX);
    value & !1
}

#[cfg(test)]
#[path = "tests/transcode/mod.rs"]
mod tests;
