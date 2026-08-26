use super::*;
use crate::format::{VideoCodec, VideoContainer};

const WEBM: &[u8] = include_bytes!("../../../decode/fixtures/tiny_av1_opus.webm");
const MP4: &[u8] = include_bytes!("../../../decode/fixtures/tiny_av1_aac.mp4");

/// The planes have to describe the frame's whole extent: luma one sample per
/// pixel, chroma one per 2x2 block, every row reachable at its own stride.
fn assert_planes_cover(frame: &VideoFrame, width: usize, height: usize) {
    let FramePayload::Yuv420Planar(planes) = &frame.payload;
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
