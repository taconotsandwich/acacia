use super::*;

use crate::tests::{MP4, WEBM};

/// The planes have to describe the frame's whole extent: luma one sample per
/// pixel, chroma one per 2x2 block, every row reachable at its own stride.
fn assert_planes_cover(frame: &VideoFrame, width: usize, height: usize) {
    let FramePayload::Yuv420Planar(planes) = &frame.payload else {
        panic!("this decoder produces planar YUV and nothing else");
    };
    let chroma_width = width.div_ceil(2);
    assert!(planes.y_stride >= width, "luma stride {}", planes.y_stride);
    assert!(
        planes.uv_stride >= chroma_width,
        "chroma stride {}",
        planes.uv_stride
    );
    assert!(planes.y.len() >= (height - 1) * planes.y_stride + width);
    let chroma_bytes = (height.div_ceil(2) - 1) * planes.uv_stride + chroma_width;
    assert!(
        planes.u.len() >= chroma_bytes,
        "Cb plane {}",
        planes.u.len()
    );
    assert!(
        planes.v.len() >= chroma_bytes,
        "Cr plane {}",
        planes.v.len()
    );
    assert_eq!(
        frame.to_rgba8().expect("planes convert").len(),
        width * height * 4
    );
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

    let audio = decoder.audio().expect("webm carries Opus audio");
    assert_eq!(audio.sample_rate, 48_000);
    assert!(audio.channels >= 1);
    assert!(!audio.samples.is_empty());

    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), 6);
    assert_planes_cover(&frames[0], 64, 64);
    assert!(frames.iter().all(|frame| frame.duration > 0.0));
}

#[test]
fn decodes_av1_aac_mp4() {
    let mut decoder = FfmpegDecoder::from_bytes(MP4).expect("mp4 decodes");
    assert_eq!(decoder.dimensions(), (64, 64));
    assert_eq!(decoder.codec(), VideoCodec::Av1);

    let audio = decoder.audio().expect("mp4 carries AAC audio");
    assert_eq!(audio.sample_rate, 48_000);
    assert!(audio.channels >= 1);
    assert!(!audio.samples.is_empty());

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
    assert_eq!(count, 6);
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
    assert_eq!(frames.len(), 6);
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
        assert_eq!(
            frame_transfer(signalled).expect("SDR"),
            TransferFunction::Srgb
        );
    }

    for (signalled, named) in [
        (Curve::SMPTE2084, "SMPTE ST 2084 (PQ)"),
        (Curve::ARIB_STD_B67, "ARIB STD-B67 (HLG)"),
    ] {
        let message = frame_transfer(signalled)
            .expect_err("HDR is refused")
            .to_string();
        assert!(message.contains(named), "{message}");
        assert!(message.contains("high dynamic range"), "{message}");
    }
}
