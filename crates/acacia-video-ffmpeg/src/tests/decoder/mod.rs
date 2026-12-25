use super::*;

use super::source::require_bound_major;
use crate::tests::{MP4, WEBM, WEBM_FRAMES};

/// FFmpeg packs a version as major, minor and micro in one number, and only
/// the major one moves the fields the bindings read.
#[test]
fn an_ffmpeg_of_another_major_version_is_refused_with_both_versions_named() {
    let packed = |major: u32, minor: u32, micro: u32| major << 16 | minor << 8 | micro;

    assert_eq!(require_bound_major("libavcodec", packed(63, 0, 0), 63), Ok(()));
    assert_eq!(require_bound_major("libavcodec", packed(63, 255, 255), 63), Ok(()));
    for loaded in [packed(62, 255, 255), packed(64, 0, 0)] {
        let refusal = require_bound_major("libavcodec", loaded, 63).expect_err("another major version");
        let major = loaded >> 16;
        assert_eq!(
            refusal,
            format!("this program loaded libavcodec {major}, but its FFmpeg bindings are for libavcodec 63")
        );
    }
}

/// The planes have to describe the frame's whole extent: luma one sample per
/// pixel, chroma one per 2x2 block, every row reachable at its own stride.
fn assert_planes_cover(frame: &VideoFrame, width: usize, height: usize) {
    let FramePayload::Yuv420Planar(planes) = &frame.payload else {
        panic!("this decoder produces planar YUV and nothing else");
    };
    let chroma_width = width.div_ceil(2);
    assert!(planes.y_stride >= width, "luma stride {}", planes.y_stride);
    assert!(planes.uv_stride >= chroma_width, "chroma stride {}", planes.uv_stride);
    assert!(planes.y.len() >= (height - 1) * planes.y_stride + width);
    let chroma_bytes = (height.div_ceil(2) - 1) * planes.uv_stride + chroma_width;
    assert!(planes.u.len() >= chroma_bytes, "Cb plane {}", planes.u.len());
    assert!(planes.v.len() >= chroma_bytes, "Cr plane {}", planes.v.len());
    assert_eq!(frame.to_rgba8().expect("planes convert").len(), width * height * 4);
}

fn drain(decoder: &mut FfmpegDecoder) -> Vec<VideoFrame> {
    let mut frames = Vec::new();
    while let Some(frame) = decoder.next_frame().expect("frame decodes") {
        frames.push(frame);
    }
    frames
}

#[test]
fn decodes_av1_opus_webm() {
    let mut decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
    assert_eq!(decoder.dimensions(), (64, 64));
    assert_eq!(decoder.codec(), VideoCodec::Av1);
    assert_eq!(decoder.container(), VideoContainer::WebM);

    let audio = decoder.audio_metadata().expect("webm carries Opus audio metadata");
    assert_eq!(audio.sample_rate, 48_000);
    assert!(audio.channels >= 1);

    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), WEBM_FRAMES);
    assert_planes_cover(&frames[0], 64, 64);
    assert!(frames.iter().all(|frame| frame.duration > 0.0));
}

#[test]
fn decodes_av1_aac_mp4() {
    let mut decoder = FfmpegDecoder::from_bytes(MP4).expect("mp4 decodes");
    assert_eq!(decoder.dimensions(), (64, 64));
    assert_eq!(decoder.codec(), VideoCodec::Av1);

    let audio = decoder.audio_metadata().expect("mp4 carries AAC audio metadata");
    assert_eq!(audio.sample_rate, 48_000);
    assert!(audio.channels >= 1);

    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), 6);
    assert_planes_cover(&frames[0], 64, 64);
}

#[test]
fn streams_all_frames() {
    let mut decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
    let mut count = 0usize;
    let mut first_rgba_len = 0usize;
    while let Some(frame) = decoder.next_frame().expect("pull frame") {
        if count == 0 {
            first_rgba_len = frame.to_rgba8().expect("first frame converts").len();
        }
        count += 1;
    }
    assert_eq!(count, WEBM_FRAMES);
    assert_eq!(first_rgba_len, 64 * 64 * 4);
}

#[test]
fn seek_repositions() {
    let mut decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
    decoder.seek(0.0).expect("seek to start");
    let first = decoder.next_frame().expect("pull").expect("frame at start");
    assert!(first.pts < 0.05, "first frame near t=0, got {}", first.pts);

    decoder.seek(0.0).expect("rewind");
    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), WEBM_FRAMES);
}

#[test]
fn decoder_drains() {
    let mut decoder = FfmpegDecoder::from_bytes(MP4).expect("mp4 decodes");
    assert_eq!(drain(&mut decoder).len(), 6);
}

#[test]
fn rejects_garbage() {
    assert!(FfmpegDecoder::from_bytes(b"not a video at all").is_err());
}

/// FFmpeg explicitly reports that teardown cannot interrupt it, so a caller
/// knows to enforce its own wait bound rather than trusting a request nobody
/// can hear.
#[test]
fn ffmpeg_reports_no_interrupt_handle() {
    let decoder = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
    assert!(decoder.interrupt_handle().is_none());
}

/// FFmpeg sees more than the runtime decoder does, and this is where that is
/// thrown away on purpose.
///
/// The conformance suite decodes one file with both backends and compares the
/// pixels. A distinction only one of them can draw would show up there as a
/// frame-by-frame disagreement that is neither backend's bug, so the editor's
/// colour model is bounded by the runtime's: SMPTE 170M and BT.470BG name
/// different chromaticities and both land on `Bt601`, which is the identity.
#[test]
fn the_primaries_are_merged_exactly_as_far_as_the_runtime_backend_merges_them() {
    use ff::util::color::Primaries;

    for signalled in [
        Primaries::BT470M,
        Primaries::BT470BG,
        Primaries::SMPTE170M,
        Primaries::SMPTE240M,
        Primaries::JEDEC_P22,
    ] {
        assert_eq!(frame_primaries(signalled), ColorPrimaries::Bt601);
    }
    assert_eq!(frame_primaries(Primaries::BT2020), ColorPrimaries::Bt2020);
    for signalled in [Primaries::BT709, Primaries::Unspecified] {
        assert_eq!(frame_primaries(signalled), ColorPrimaries::Bt709);
    }
}

/// The same refusal the runtime backend makes, at the earlier boundary.
///
/// An HDR source that reached a player would be a file the editor imported and
/// said nothing about, so the editor has to refuse it in the same words -- and
/// a game that acts on the message must not have to know which decoder read
/// the file.
#[test]
fn high_dynamic_range_is_refused_here_too_and_by_name() {
    use ff::util::color::TransferCharacteristic as Curve;

    assert_eq!(
        frame_transfer(Curve::GAMMA22).expect("gamma 2.2 is SDR"),
        TransferFunction::Gamma22
    );
    assert_eq!(
        frame_transfer(Curve::GAMMA28).expect("gamma 2.8 is SDR"),
        TransferFunction::Gamma28
    );
    assert_eq!(
        frame_transfer(Curve::Linear).expect("linear is SDR"),
        TransferFunction::Linear
    );
    for signalled in [Curve::BT709, Curve::IEC61966_2_1, Curve::Unspecified] {
        assert_eq!(frame_transfer(signalled).expect("SDR"), TransferFunction::Srgb);
    }

    for (signalled, named) in [
        (Curve::SMPTE2084, "SMPTE ST 2084 (PQ)"),
        (Curve::ARIB_STD_B67, "ARIB STD-B67 (HLG)"),
    ] {
        let message = frame_transfer(signalled).expect_err("HDR is refused").to_string();
        assert!(message.contains(named), "{message}");
        assert!(message.contains("high dynamic range"), "{message}");
    }
}

/// The two backends read the same bytes and have to answer the same way about
/// when each frame is shown.
///
/// This is not two implementations of one calculation being compared against
/// each other -- it is the engine's timing contract asserted across the seam it
/// is most likely to drift at. The two decoders reach the same numbers by
/// different routes: FFmpeg times a frame from the following frame's
/// presentation stamp, rav1d carries the container's own per-packet duration
/// through the reorder, and the two containers state a clip's length in
/// different places. A conformance run finding the two disagreeing here would
/// be reporting a difference in preference rather than in decoding, which is
/// the failure this exists to prevent.
#[test]
fn the_engine_backend_times_this_clip_the_same_way() {
    /// The fixture's timestamps are stated in whole milliseconds, and the two
    /// decoders round them at different points.
    const SLACK: f64 = 1.5e-3;

    let source = acacia_video::MemorySource::new(WEBM);
    let registry = acacia_video::default_registry().expect("the engine has a registry");
    let request = acacia_video::DecodeRequest::new(
        acacia_video::VideoCodec::Av1,
        acacia_video::VideoContainer::WebM,
        64,
        64,
    );
    let (mut engine, _) = registry
        .open(&request, source, acacia_video::DecodeOptions::default())
        .expect("the engine backend opens the fixture");

    let mut ours = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");
    assert!(
        (ours.duration() - engine.duration()).abs() < SLACK,
        "FFmpeg says {}s where the engine says {}s",
        ours.duration(),
        engine.duration()
    );

    let mine = drain(&mut ours);
    let mut theirs = Vec::new();
    while let Some(frame) = engine.next_frame().expect("frame decodes") {
        theirs.push(frame);
    }
    assert_eq!(mine.len(), theirs.len(), "the two decoded different clips");
    for (index, (mine, theirs)) in mine.iter().zip(&theirs).enumerate() {
        assert!(
            (mine.pts - theirs.pts).abs() < SLACK,
            "frame {index} at {} for FFmpeg and {} for the engine",
            mine.pts,
            theirs.pts
        );
        assert!(
            (mine.duration - theirs.duration).abs() < SLACK,
            "frame {index} lasts {} for FFmpeg and {} for the engine",
            mine.duration,
            theirs.duration
        );
    }
}

/// Both backends answer a seek the same way: the frame that lands covers the
/// requested time. A conformance run finding one landing before the other
/// would be a real difference in what a player shows after a scrub, so the two
/// are compared on the same file rather than each against its own expectation.
#[test]
fn the_engine_backend_seeks_this_clip_the_same_way() {
    const SLACK: f64 = 1.5e-3;

    let source = acacia_video::MemorySource::new(WEBM);
    let registry = acacia_video::default_registry().expect("the engine has a registry");
    let request = acacia_video::DecodeRequest::new(
        acacia_video::VideoCodec::Av1,
        acacia_video::VideoContainer::WebM,
        64,
        64,
    );
    let (mut engine, _) = registry
        .open(&request, source, acacia_video::DecodeOptions::default())
        .expect("the engine backend opens the fixture");
    let mut ours = FfmpegDecoder::from_bytes(WEBM).expect("webm decodes");

    for target in [0.0, 0.02, 0.06, 0.1] {
        ours.seek(target).expect("FFmpeg seeks");
        engine.seek(target).expect("the engine backend seeks");
        let mine = ours
            .next_frame()
            .expect("FFmpeg decodes")
            .expect("a frame after the seek");
        let theirs = engine
            .next_frame()
            .expect("the engine backend decodes")
            .expect("a frame after the seek");
        assert!(
            mine.pts + mine.duration > target - SLACK,
            "FFmpeg landed at {} lasting {}, before {target}",
            mine.pts,
            mine.duration
        );
        assert!(
            (mine.pts - theirs.pts).abs() < SLACK,
            "FFmpeg landed at {} where the engine landed at {}",
            mine.pts,
            theirs.pts
        );
    }
}
