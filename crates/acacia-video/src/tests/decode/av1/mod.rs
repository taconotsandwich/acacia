use std::sync::Arc;

use super::backend::Av1Backend;
use super::decoder::{color_primaries, transfer_function, Av1Decoder};
use crate::decode::budget::DecodeThreads;
use crate::decode::registry::{
    BackendId, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported,
};
use crate::decode::{Demuxer, FramePayload, VideoDecoder, VideoError, VideoFrame};
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use crate::source::{MemorySource, VideoSource};

mod fixtures;
mod sha256;

const WEBM: &[u8] = include_bytes!("../../../decode/fixtures/stereo_audio.webm");
const MP4: &[u8] = include_bytes!("../../../decode/fixtures/contracts/tiny_av1_aac.mp4");

const MP4_FRAMES: usize = 6;
const SIZE: u32 = 64;

fn ordinary_frame_count() -> usize {
    fixtures::manifested_frame_count("stereo_audio.webm")
}

fn open(bytes: &'static [u8]) -> Av1Decoder {
    Av1Decoder::open(MemorySource::new(bytes), false, DecodeThreads::default())
        .expect("fixture opens")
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

    let mut decoder =
        Av1Decoder::open(source, false, DecodeThreads::default()).expect("fixture opens");
    assert_eq!(decoder.dimensions(), (SIZE, SIZE));
    assert_eq!(decoder.container(), VideoContainer::WebM);
    assert_eq!(decoder.codec(), VideoCodec::Av1);

    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), ordinary_frame_count());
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
    assert_eq!(drain(&mut decoder).len(), MP4_FRAMES);
}

/// Hardware sessions need the configuration record before they can accept a
/// packet. The marker and version byte proves this is an AV1 configuration
/// record rather than an arbitrary non-empty private-data blob.
#[test]
fn both_containers_surface_the_av1_configuration_record() {
    for (name, bytes) in [("WebM", WEBM), ("MP4", MP4)] {
        let demuxer = Demuxer::open(MemorySource::new(bytes), Arc::default())
            .unwrap_or_else(|error| panic!("{name} fixture demuxes: {error}"));
        let configuration = demuxer
            .video()
            .codec_configurations
            .first()
            .unwrap_or_else(|| panic!("{name} fixture has an AV1 configuration record"));
        assert_eq!(
            configuration.first().copied(),
            Some(0x81),
            "{name} AV1 configuration marker and version"
        );
    }
}
/// Presentation timestamps come out in order and inside the stated duration.
#[test]
fn frames_are_timed_from_the_container() {
    let mut decoder = open(WEBM);
    let frame_rate = decoder.frame_rate();
    let duration = decoder.duration();

    let frames = drain(&mut decoder);
    assert_eq!(frames.len(), ordinary_frame_count());
    let stated_rate = frames.first().expect("a first frame").duration.recip() as f32;
    assert!(
        (frame_rate - stated_rate).abs() < 0.01,
        "frame rate {frame_rate} disagrees with the first packet's {stated_rate}"
    );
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
    assert!(
        duration - (last.pts + last.duration) < last.duration,
        "the video ends before the stated {duration}s duration"
    );
}

/// Seeking decodes forward from the enclosing keyframe and throws away what it
/// passes, so the first frame after a seek covers the requested time rather
/// than preceding it.
#[test]
fn a_seek_lands_on_the_frame_covering_the_requested_time() {
    let first = drain(&mut open(WEBM))
        .into_iter()
        .next()
        .expect("the fixture has a frame");
    let target = first.pts + first.duration / 2.0;
    let mut decoder = open(WEBM);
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
    assert_eq!(drain(&mut decoder).len(), ordinary_frame_count());
    decoder.seek(0.0).expect("seek succeeds");
    assert_eq!(drain(&mut decoder).len(), ordinary_frame_count());
}
/// The audio track is described from the container without any of it being
/// decoded, so the importer can report a clip's soundtrack without paying for
/// its samples.
#[test]
fn audio_is_described_without_being_decoded() {
    let decoder = open(WEBM);
    let audio = decoder.audio_metadata().expect("the fixture has audio");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert_eq!(audio.sample_rate, 48_000);
    assert!(audio.channels >= 1);
    assert!(
        decoder.audio().is_none(),
        "audio was not asked for and must not be decoded anyway"
    );
}

/// Opus decodes here too, so a clip with a soundtrack no longer has to leave
/// this backend to be heard.
///
/// The sample count is checked against the video duration rather than against
/// a recorded number: audio and video are stated separately in the container
/// and the mixer treats a clip as one timeline, so the two spans matching is
/// the property that matters.
#[test]
fn opus_decodes_into_the_video_timeline() {
    let decoder = Av1Decoder::open(MemorySource::new(WEBM), true, DecodeThreads::default())
        .expect("fixture opens");
    let metadata = decoder.audio_metadata().expect("the fixture has audio");
    let audio = decoder.audio().expect("the soundtrack decodes");

    assert_eq!(audio.sample_rate, 48_000);
    assert_eq!(audio.channels, metadata.channels);
    let frames = (decoder.duration() * 48_000.0).round() as usize;
    assert_eq!(audio.samples.len(), frames * usize::from(audio.channels));
    assert!(
        audio.samples.iter().any(|sample| sample.abs() > 1.0e-4),
        "the fixture's soundtrack is not silence"
    );
    assert!(
        audio.samples.iter().all(|sample| sample.is_finite()),
        "decoded samples are finite"
    );
}

/// A soundtrack the Rust path cannot decode is refused at open rather than
/// dropped, because a clip that silently lost its audio looks like it played.
#[test]
fn a_non_opus_soundtrack_is_refused_rather_than_dropped() {
    let error = Av1Decoder::open(MemorySource::new(MP4), true, DecodeThreads::default())
        .err()
        .expect("AAC is not the canonical profile");
    assert!(
        matches!(&error, VideoError::Unsupported(message) if message.contains("aac")),
        "expected an unsupported-codec refusal, got {error}"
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

    // The canonical profile's soundtrack is served here; anything else has to
    // reach a backend that can decode it rather than being played silently.
    let with_opus = playable.clone().with_audio(Some(VideoAudioCodec::Opus));
    assert!(backend.probe(&with_opus).is_ok());
    let with_aac = playable.with_audio(Some(VideoAudioCodec::Aac));
    assert_eq!(
        backend.probe(&with_aac),
        Err(Unsupported::AudioCodec(VideoAudioCodec::Aac))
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
    assert_eq!(frames, ordinary_frame_count());
}

/// The runtime backend exposes a cooperative interrupt, and once it is pulled
/// the next decode is attributed to shutdown rather than to damaged media or
/// an ordinary end of stream.
#[test]
fn pulling_the_interrupt_handle_stops_the_next_decode_as_interrupted() {
    let mut decoder = open(WEBM);
    assert!(
        decoder
            .next_frame()
            .expect("the fixture decodes before interruption")
            .is_some(),
        "the decoder was not already at end of stream"
    );
    let interrupt = decoder
        .interrupt_handle()
        .expect("the AV1 backend is interruptible");

    interrupt.interrupt();

    assert!(matches!(decoder.next_frame(), Err(VideoError::Interrupted)));
}

/// The colour metadata the bitstream signals, mapped rather than assumed.
///
/// Two of these say the engine deliberately does less than it could.
/// `re_rav1d` reports H.273 primaries 5 (the 625-line PAL set) and 6 (SMPTE
/// 170M, the 525-line NTSC set) as one `BT470BG` value, so the two standard-
/// definition sets are indistinguishable by the time they arrive here.
/// Measured over 200,000 random colours, ignoring 601 primaries costs 4.41
/// levels of mean error on 170M content while applying the 625-line set's
/// matrix to it costs 6.92 -- so the merged value maps to the identity, and
/// guessing is the thing that would be wrong.
#[test]
fn the_signalled_primaries_choose_a_gamut() {
    use crate::decode::ColorPrimaries;
    use re_rav1d::dav1d::pixel;

    for signalled in [
        pixel::ColorPrimaries::BT470M,
        pixel::ColorPrimaries::BT470BG,
        pixel::ColorPrimaries::ST240M,
        pixel::ColorPrimaries::Tech3213,
    ] {
        assert_eq!(color_primaries(signalled), ColorPrimaries::Bt601);
    }
    assert_eq!(
        color_primaries(pixel::ColorPrimaries::BT2020),
        ColorPrimaries::Bt2020
    );
    // Unspecified falls back to the output's own primaries rather than to a
    // resolution heuristic. Dimensions are evidence about what an encoder did
    // with a matrix; they say nothing about which display a colourist graded
    // on, and guessing there rotates a gamut that was never rotated.
    for signalled in [
        pixel::ColorPrimaries::BT709,
        pixel::ColorPrimaries::Unspecified,
    ] {
        assert_eq!(color_primaries(signalled), ColorPrimaries::Bt709);
    }
}

#[test]
fn the_signalled_transfer_chooses_a_curve_or_refuses_the_source() {
    use crate::decode::TransferFunction;
    use re_rav1d::dav1d::pixel::TransferCharacteristic as Curve;

    assert_eq!(
        transfer_function(Curve::BT470M).expect("gamma 2.2 is SDR"),
        TransferFunction::Gamma22
    );
    assert_eq!(
        transfer_function(Curve::BT470BG).expect("gamma 2.8 is SDR"),
        TransferFunction::Gamma28
    );
    assert_eq!(
        transfer_function(Curve::Linear).expect("linear is SDR"),
        TransferFunction::Linear
    );
    for signalled in [Curve::BT1886, Curve::SRGB, Curve::Unspecified] {
        assert_eq!(
            transfer_function(signalled).expect("SDR"),
            TransferFunction::Srgb
        );
    }

    // HDR is refused by name rather than approximated, and the name is the
    // point: a game can act on "this source signals PQ" and cannot act on a
    // flat grey picture.
    for (signalled, named) in [
        (Curve::PerceptualQuantizer, "SMPTE ST 2084 (PQ)"),
        (Curve::HybridLogGamma, "ARIB STD-B67 (HLG)"),
    ] {
        let error = transfer_function(signalled).expect_err("HDR is refused");
        let message = error.to_string();
        assert!(message.contains(named), "{message}");
        assert!(message.contains("high dynamic range"), "{message}");
    }
}

/// The duration a container states per packet reaches the frame that packet
/// produced, rather than one nominal value standing in for all of them.
///
/// rav1d reorders, so by the time a picture emerges the packet it came from is
/// several packets back -- carrying the duration alongside the timestamp is
/// what keeps the pair together, and this is the test that says so. It reads
/// the container twice: once through the demuxer for what was stated, once
/// through the decoder for what came out. A constant duration would pass an
/// ordinary constant-rate check, so it is checked packet by packet.
#[test]
fn each_frames_duration_is_the_one_its_packet_stated() {
    let mut demuxer =
        Demuxer::open(MemorySource::new(WEBM), Arc::default()).expect("fixture demuxes");
    let mut stated = Vec::new();
    while let Some(packet) = demuxer.next_video_packet().expect("packet reads") {
        stated.push(packet.duration.expect("the fixture states durations"));
    }

    let frames = drain(&mut open(WEBM));
    assert_eq!(frames.len(), stated.len());
    for (index, (frame, want)) in frames.iter().zip(&stated).enumerate() {
        assert!(
            (frame.duration - want).abs() < 1e-6,
            "frame {index} lasts {} where its packet said {want}",
            frame.duration
        );
    }
}

/// Frames tile the clip: in order, never overlapping, and covering it to the
/// end. A frame that began before its predecessor finished would be shown
/// twice, and a clip whose frames stop short of its stated length ends on a
/// held picture.
///
/// The tiling is near-exact rather than exact because Matroska states both
/// timestamps and block durations in milliseconds. The slack is one container
/// tick, so changing the fixture's rate cannot turn this into a hidden nominal
/// frame-duration assumption.
#[test]
fn the_frames_tile_the_clip_without_a_gap() {
    /// One millisecond, the fixture's timestamp resolution, and a little.
    const SLACK: f64 = 1.5e-3;

    let mut decoder = open(WEBM);
    let duration = decoder.duration();
    let frames = drain(&mut decoder);
    for pair in frames.windows(2) {
        let end = pair[0].pts + pair[0].duration;
        let gap = pair[1].pts - end;
        assert!(
            (-1e-9..SLACK).contains(&gap),
            "a frame ending at {end} is followed by one starting at {}",
            pair[1].pts
        );
    }
    // The picture reaches the end of the clip, but need not be the thing that
    // defines it: the clip is as long as its longest track, and this fixture's
    // Opus packet padding can outlast the picture by a few milliseconds. So
    // the claim is that the picture covers the clip to within one frame --
    // tight enough to catch frames stopping halfway, loose enough to be true
    // of a clip whose audio runs on.
    let last = frames.last().expect("a last frame");
    let end = last.pts + last.duration;
    let short = duration - end;
    assert!(
        (-SLACK..last.duration).contains(&short),
        "the frames cover {end}s of a {duration}s clip"
    );
}

/// The end of the stream is a state rather than an event: everything the
/// decoder still held comes out first, and then asking again keeps answering
/// the same way instead of erroring or starting over.
#[test]
fn the_end_of_the_stream_is_reported_the_same_way_every_time() {
    let mut decoder = open(WEBM);
    assert_eq!(drain(&mut decoder).len(), ordinary_frame_count());
    for _ in 0..3 {
        assert!(
            decoder
                .next_frame()
                .expect("asking past the end is not an error")
                .is_none(),
            "the decoder produced a frame after the stream ended"
        );
    }
}
