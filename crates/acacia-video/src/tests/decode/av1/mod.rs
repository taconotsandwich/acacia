use std::sync::Arc;

use super::backend::Av1Backend;
use super::decoder::Av1Decoder;
use crate::decode::registry::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported,
};
use crate::decode::{FramePayload, VideoDecoder, VideoFrame};
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use crate::source::{MemorySource, VideoSource};

const WEBM: &[u8] = include_bytes!("../../../decode/fixtures/tiny_av1_opus.webm");
const MP4: &[u8] = include_bytes!("../../../decode/fixtures/tiny_av1_aac.mp4");

/// The fixtures hold six frames at 64x64.
const FRAMES: usize = 6;
const SIZE: u32 = 64;

fn open(bytes: &'static [u8]) -> Av1Decoder {
    Av1Decoder::open(MemorySource::new(bytes)).expect("fixture opens")
}

fn drain(decoder: &mut Av1Decoder) -> Vec<VideoFrame> {
    let mut frames = Vec::new();
    while let Some(frame) = decoder.next_frame().expect("frame decodes") {
        frames.push(frame);
    }
    frames
}

/// Every row of every plane has to be reachable at its own stride.
fn assert_planes_cover(frame: &VideoFrame) {
    let FramePayload::Yuv420Planar(planes) = &frame.payload;
    let width = frame.width as usize;
    let height = frame.height as usize;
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
}

/// The whole point of the backend: the canonical profile plays with no FFmpeg
/// in the process and no path on disk. `MemorySource` has neither -- it is a
/// byte range and nothing else, which is what a packed asset archive hands
/// over.
#[test]
fn the_canonical_profile_decodes_from_bytes_alone() {
    let source = MemorySource::new(WEBM);
    assert!(
        source.path().is_none(),
        "the fixture source must not offer a path, or this proves nothing"
    );

    let mut decoder = Av1Decoder::open(source).expect("fixture opens");
    assert_eq!(decoder.dimensions(), (SIZE, SIZE));
    assert_eq!(decoder.container(), VideoContainer::WebM);
    assert_eq!(decoder.codec(), VideoCodec::Av1);

    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), FRAMES);
    for frame in &frames {
        assert_eq!((frame.width, frame.height), (SIZE, SIZE));
        assert_planes_cover(frame);
    }
}

/// Symphonia's MP4 reader does not identify AV1 and reports the null codec id,
/// so the decoder cannot take the demuxer's word for what a track holds. It
/// decodes anyway, which is the behaviour this pins: an unnamed codec is not a
/// rejection.
#[test]
fn mp4_decodes_although_the_demuxer_cannot_name_the_codec() {
    let mut decoder = open(MP4);
    assert_eq!(decoder.container(), VideoContainer::Mp4);
    assert_eq!(drain(&mut decoder).len(), FRAMES);
}

/// Presentation timestamps come out in order and inside the stated duration.
#[test]
fn frames_are_timed_from_the_container() {
    let mut decoder = open(WEBM);
    let frame_rate = decoder.frame_rate();
    let duration = decoder.duration();
    assert!(
        (frame_rate - 30.0).abs() < 1.0,
        "frame rate {frame_rate} is not about 30"
    );
    assert!(
        (0.15..0.25).contains(&duration),
        "duration {duration} is not about 0.2s"
    );

    let frames = drain(&mut decoder);
    assert_eq!(frames.first().expect("a first frame").pts, 0.0);
    for pair in frames.windows(2) {
        assert!(
            pair[1].pts > pair[0].pts,
            "timestamps {} then {} are not increasing",
            pair[0].pts,
            pair[1].pts
        );
    }
    let last = frames.last().expect("a last frame");
    assert!(
        last.pts < duration,
        "last frame at {} is past the {duration}s duration",
        last.pts
    );
}

/// Seeking decodes forward from the enclosing keyframe and throws away what it
/// passes, so the first frame after a seek covers the requested time rather
/// than preceding it.
#[test]
fn a_seek_lands_on_the_frame_covering_the_requested_time() {
    let mut decoder = open(WEBM);
    let target = 0.1;
    decoder.seek(target).expect("seek succeeds");
    let frame = decoder
        .next_frame()
        .expect("frame decodes")
        .expect("a frame after the seek");
    assert!(
        frame.pts + frame.duration > target,
        "frame at {} lasting {} ends before {target}",
        frame.pts,
        frame.duration
    );
}

/// Seeking to zero after playing out returns the whole clip again, which is
/// what looping needs.
#[test]
fn seeking_to_the_start_replays_the_clip() {
    let mut decoder = open(WEBM);
    assert_eq!(drain(&mut decoder).len(), FRAMES);
    decoder.seek(0.0).expect("seek succeeds");
    assert_eq!(drain(&mut decoder).len(), FRAMES);
}

/// The audio track is described from the container without any of it being
/// decoded, which is what the importer reads and what a `None` from `audio()`
/// deliberately does not hide.
#[test]
fn audio_is_described_but_not_decoded() {
    let decoder = open(WEBM);
    let audio = decoder.audio_metadata().expect("the fixture has audio");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert_eq!(audio.sample_rate, 48_000);
    assert!(audio.channels >= 1);
    assert!(
        decoder.audio().is_none(),
        "this backend does not decode audio yet and must not claim to"
    );
}

/// A backend's probe answers about the media, and this one has no device to be
/// unavailable on. Each refusal names what it refused.
#[test]
fn the_backend_declines_what_it_cannot_decode() {
    let backend = Av1Backend;
    assert_eq!(backend.id(), BackendId::Av1Software);

    let playable = DecodeRequest::new(VideoCodec::Av1, VideoContainer::WebM, SIZE, SIZE);
    assert!(backend.probe(&playable).is_ok());

    let wrong_codec = DecodeRequest::new(VideoCodec::H264, VideoContainer::Mp4, SIZE, SIZE);
    assert_eq!(
        backend.probe(&wrong_codec),
        Err(Unsupported::Codec(VideoCodec::H264))
    );

    let wrong_container = DecodeRequest::new(VideoCodec::Av1, VideoContainer::Ogg, SIZE, SIZE);
    assert_eq!(
        backend.probe(&wrong_container),
        Err(Unsupported::Container(VideoContainer::Ogg))
    );

    // Declining an audio request is what stops a clip with a soundtrack from
    // being played silently here instead of on a backend that can decode it.
    let with_audio = playable.with_audio(Some(VideoAudioCodec::Opus));
    assert_eq!(
        backend.probe(&with_audio),
        Err(Unsupported::AudioCodec(VideoAudioCodec::Opus))
    );
}

/// Opening goes through the trait object the registry hands out, so the boxed
/// form decodes exactly as the concrete one does.
#[test]
fn the_backend_opens_a_decoder_through_the_trait() {
    let source: Arc<dyn VideoSource> = MemorySource::new(WEBM);
    let mut decoder = Av1Backend
        .open(source, DecodeOptions::default())
        .expect("the backend opens the fixture");
    let mut frames = 0;
    while decoder.next_frame().expect("frame decodes").is_some() {
        frames += 1;
    }
    assert_eq!(frames, FRAMES);
}
