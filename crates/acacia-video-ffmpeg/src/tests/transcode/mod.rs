use super::*;

use std::time::{Duration, Instant};

use acacia_video::{DecodeInterrupt, InterruptFlag, VideoAudioCodec, VideoCodec, VideoContainer};

use crate::tests::{MP4, WEBM};
use crate::{inspect, validate, validate_with_deadline};

/// Transcode `bytes` into a temporary directory and hand back the result plus
/// the bytes that were written, so a test can inspect the artifact itself
/// rather than trust the report about it.
fn transcode_bytes(bytes: &[u8], mut options: TranscodeOptions<'_>) -> (TranscodeReport, Vec<u8>) {
    let dir = tempfile::tempdir().expect("temp dir");
    let output = dir.path().join("out.webm");
    let report = transcode(bytes, &output, &mut options).expect("the source transcodes");
    let written = std::fs::read(&output).expect("the artifact exists");
    (report, written)
}

/// The whole point of the transcoder: whatever went in, what comes out is the
/// one profile the player decodes.
#[test]
fn a_transcode_produces_the_profile_the_engine_plays() {
    let (report, written) = transcode_bytes(WEBM, TranscodeOptions::default());
    let inspection = inspect(&written).expect("the artifact reads");

    assert_eq!(inspection.codec, VideoCodec::Av1);
    assert_eq!(inspection.container, VideoContainer::WebM);
    assert!(
        inspection.codec.is_playable(),
        "the engine's own backends decode what this writes"
    );
    let audio = inspection.audio.expect("the soundtrack came over");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert!(audio.codec.is_playable());
    assert_eq!(audio.sample_rate, 48_000, "Opus codes at one rate");
    assert_eq!((report.width, report.height), (64, 64));
    assert!(report.frames > 0, "frames reached the encoder");
    assert!(report.audio_samples > 0, "samples reached the encoder");
}

/// AAC in MP4 is exactly what the engine cannot play, and it is what an author
/// most often has. A source refused by [`crate::inspect`]'s profile check has
/// to survive this path or the check is a wall rather than a gate.
#[test]
fn a_source_no_backend_can_play_becomes_one_every_backend_can() {
    let source = inspect(MP4).expect("the source reads");
    assert!(
        !source
            .audio
            .expect("the source has audio")
            .codec
            .is_playable(),
        "the fixture is chosen because its soundtrack is unplayable"
    );

    let (_, written) = transcode_bytes(MP4, TranscodeOptions::default());
    let result = inspect(&written).expect("the artifact reads");
    assert!(result.audio.expect("audio").codec.is_playable());
}

/// The artifact is not merely well-labelled: every packet in it decodes.
#[test]
fn the_artifact_decodes_all_the_way_through() {
    let (report, written) = transcode_bytes(WEBM, TranscodeOptions::default());
    let metadata = validate(&written).expect("every packet decodes");
    assert_eq!((metadata.width, metadata.height), (64, 64));
    assert_eq!(
        metadata.frame_count.unwrap_or_default() as u64,
        report.frames,
        "the report counts the frames the artifact actually carries"
    );
}

#[test]
fn a_callback_observes_every_written_frame_in_order() {
    let mut observed = Vec::new();
    let mut record = |completed| observed.push(completed);
    let options = TranscodeOptions {
        frame_progress: Some(&mut record),
        ..TranscodeOptions::default()
    };

    let (report, _) = transcode_bytes(WEBM, options);

    assert_eq!(observed, (1..=report.frames).collect::<Vec<_>>());
}

/// An import that does not want the soundtrack gets a file with no audio
/// stream at all, rather than a silent one that still costs bytes.
#[test]
fn an_import_may_drop_the_soundtrack() {
    let options = TranscodeOptions {
        keep_audio: false,
        ..TranscodeOptions::default()
    };
    let (report, written) = transcode_bytes(WEBM, options);
    let inspection = inspect(&written).expect("the artifact reads");

    assert!(inspection.audio.is_none(), "no audio track was written");
    assert_eq!(inspection.streams, 1);
    assert_eq!(report.audio_encoder, None);
    assert_eq!(report.audio_samples, 0);
}

/// The report names the encoder that ran, because two hosts carrying
/// different FFmpeg builds produce different bytes for one source.
#[test]
fn the_report_names_the_encoder_that_ran() {
    let (report, _) = transcode_bytes(WEBM, TranscodeOptions::default());
    assert!(
        ["libsvtav1", "libaom-av1", "librav1e"].contains(&report.video_encoder.as_str()),
        "an encoder from the candidate list ran, not {}",
        report.video_encoder
    );
    assert!(
        matches!(report.audio_encoder.as_deref(), Some("libopus" | "opus")),
        "an Opus encoder ran, not {:?}",
        report.audio_encoder
    );
}

/// Same refusal an empty source gets everywhere else in this crate, rather
/// than a probe score from FFmpeg.
#[test]
fn an_empty_source_is_refused_by_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut options = TranscodeOptions::default();
    let error = transcode(&[], &dir.path().join("out.webm"), &mut options)
        .expect_err("nothing to transcode");
    assert!(matches!(error, acacia_video::VideoError::Empty), "{error}");
}

#[test]
fn a_past_deadline_interrupts_before_an_artifact_is_opened() {
    let dir = tempfile::tempdir().expect("temp dir");
    let output = dir.path().join("out.webm");
    let mut options = TranscodeOptions {
        deadline: Some(Instant::now() - Duration::from_secs(1)),
        ..TranscodeOptions::default()
    };

    let error = transcode(MP4, &output, &mut options).expect_err("the budget already expired");

    assert!(
        matches!(error, acacia_video::VideoError::Interrupted),
        "{error}"
    );
    assert!(!output.exists(), "no finished artifact was written");
}

#[test]
fn a_cancelled_transcode_reports_the_same_interrupted_error_as_an_expired_deadline() {
    let dir = tempfile::tempdir().expect("temp dir");
    let output = dir.path().join("out.webm");
    let interrupt = InterruptFlag::default();
    let mut cancel_after_first_frame = |_| interrupt.interrupt();
    let mut options = TranscodeOptions {
        interrupt: Some(&interrupt),
        frame_progress: Some(&mut cancel_after_first_frame),
        ..TranscodeOptions::default()
    };

    let error = transcode(WEBM, &output, &mut options)
        .expect_err("the interrupt requested during transcoding stops the run");

    assert!(matches!(error, acacia_video::VideoError::Interrupted));
}

#[test]
fn a_past_deadline_interrupts_validation() {
    let deadline = Some(Instant::now() - Duration::from_secs(1));
    let error =
        validate_with_deadline(MP4, deadline).expect_err("the validation budget already expired");

    assert!(
        matches!(error, acacia_video::VideoError::Interrupted),
        "{error}"
    );
}

/// A ceiling on one axis moves the other with it. A picture that came out
/// stretched would be worse than one that came out too large.
#[test]
fn a_ceiling_on_one_axis_keeps_the_picture_in_shape() {
    let options = TranscodeOptions {
        max_width: 640,
        ..TranscodeOptions::default()
    };
    assert_eq!(fit(1920, 1080, &options), (640, 360));

    let options = TranscodeOptions {
        max_height: 360,
        ..TranscodeOptions::default()
    };
    assert_eq!(fit(1920, 1080, &options), (640, 360));
}

/// Both ceilings apply, and the tighter one wins. Applying only the first
/// would leave a panorama over the height limit it was also given.
#[test]
fn the_tighter_of_the_two_ceilings_decides() {
    let options = TranscodeOptions {
        max_width: 1280,
        max_height: 360,
        ..TranscodeOptions::default()
    };
    assert_eq!(fit(1920, 1080, &options), (640, 360));
}

/// A source already inside both ceilings is left alone. Upscaling to a ceiling
/// would invent detail and pay bitrate for it.
#[test]
fn a_source_inside_the_ceilings_is_not_resized() {
    let options = TranscodeOptions {
        max_width: 1920,
        max_height: 1080,
        ..TranscodeOptions::default()
    };
    assert_eq!(fit(640, 480, &options), (640, 480));
}

/// 4:2:0 has one chroma sample per two luma samples on each axis, so an odd
/// dimension has no whole chroma plane to describe it and every AV1 encoder
/// refuses one. Rounding down rather than up keeps the result inside the
/// ceiling that produced it.
#[test]
fn an_odd_dimension_is_rounded_down_to_even() {
    let options = TranscodeOptions {
        max_width: 101,
        ..TranscodeOptions::default()
    };
    let (width, height) = fit(303, 101, &options);
    assert_eq!(width % 2, 0);
    assert_eq!(height % 2, 0);
    assert!(width <= 101, "rounding stayed inside the ceiling");
}
