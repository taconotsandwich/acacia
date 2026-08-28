use super::*;

use acacia_video::{VideoAudioCodec, VideoAudioMetadata, VideoCodec, VideoContainer};

const WEBM: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/stereo_audio.webm");

fn pixel_width_value(bytes: &[u8]) -> usize {
    let cluster = bytes
        .windows(4)
        .position(|window| window == [0x1f, 0x43, 0xb6, 0x75])
        .expect("the fixture has a Matroska Cluster");
    let values = bytes[..cluster]
        .windows(3)
        .enumerate()
        .filter_map(|(offset, window)| (window == [0xb0, 0x81, 64]).then_some(offset + 2))
        .collect::<Vec<_>>();
    assert_eq!(
        values.len(),
        1,
        "the video track has one one-byte PixelWidth element"
    );
    values[0]
}

/// A clip nothing about which is remarkable: ten seconds of 1080p30 AV1 with a
/// stereo Opus soundtrack, in a WebM carrying nothing else. Every test below
/// changes one field of it, so what a test is about is the line it edits.
fn ordinary() -> SourceInspection {
    SourceInspection {
        codec: VideoCodec::Av1,
        container: VideoContainer::WebM,
        width: 1920,
        height: 1080,
        frame_rate: 30.0,
        frame_count: Some(300),
        duration: 10.0,
        audio: Some(VideoAudioMetadata {
            codec: VideoAudioCodec::Opus,
            sample_rate: 48_000,
            channels: 2,
        }),
        streams: 2,
        metadata_bytes: 64,
    }
}

#[test]
fn an_ordinary_clip_clears_every_limit() {
    assert_eq!(VideoLimits::default().check(&ordinary()), Ok(()));
}

#[test]
fn a_picture_wider_than_the_limit_is_refused_by_name() {
    let mut inspection = ordinary();
    inspection.width = 10_000;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("10000 pixels wide is over the limit");
    assert_eq!(error.limit, VideoLimit::Width);
    assert_eq!((error.stated, error.max), (10_000.0, 7680.0));
    let message = error.to_string();
    assert!(
        message.contains("picture width") && message.contains("10000") && message.contains("7680"),
        "the message names the limit, the claim, and the ceiling: {message}"
    );
}

#[test]
fn a_picture_taller_than_the_limit_is_refused() {
    let mut inspection = ordinary();
    inspection.height = 8000;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("too tall");
    assert_eq!(error.limit, VideoLimit::Height);
}

/// The area limit is not the two dimension limits restated. Raise one of them
/// -- which the importer settings will let a project do -- and a picture can
/// clear both while being larger than anything should decode.
#[test]
fn a_shape_that_clears_both_dimensions_is_still_judged_on_its_area() {
    let limits = VideoLimits {
        max_width: 32_768,
        ..VideoLimits::default()
    };
    let mut inspection = ordinary();
    inspection.width = 30_000;
    inspection.height = 1200;

    let error = limits
        .check(&inspection)
        .expect_err("36 megapixels is too many");
    assert_eq!(error.limit, VideoLimit::Pixels);
    assert_eq!(error.stated, 36_000_000.0);
}

#[test]
fn a_clip_longer_than_the_limit_is_refused() {
    let mut inspection = ordinary();
    inspection.duration = 5.0 * 60.0 * 60.0;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("five hours is too long");
    assert_eq!(error.limit, VideoLimit::Duration);
}

#[test]
fn a_rate_over_the_limit_is_refused() {
    let mut inspection = ordinary();
    inspection.frame_rate = 1000.0;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("too fast");
    assert_eq!(error.limit, VideoLimit::FrameRate);
}

#[test]
fn a_container_carrying_too_many_streams_is_refused() {
    let mut inspection = ordinary();
    inspection.streams = 500;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("500 streams is too many");
    assert_eq!(error.limit, VideoLimit::Streams);
}

#[test]
fn a_soundtrack_over_the_channel_and_rate_limits_is_refused() {
    let mut inspection = ordinary();
    inspection.audio = Some(VideoAudioMetadata {
        codec: VideoAudioCodec::Opus,
        sample_rate: 48_000,
        channels: 64,
    });
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("64 channels is too many");
    assert_eq!(error.limit, VideoLimit::AudioChannels);

    let mut inspection = ordinary();
    inspection.audio = Some(VideoAudioMetadata {
        codec: VideoAudioCodec::Opus,
        sample_rate: 768_000,
        channels: 2,
    });
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("768 kHz is over the limit");
    assert_eq!(error.limit, VideoLimit::SampleRate);
}

/// A clip with no soundtrack is not judged on one. The audio limits sit behind
/// the `Option`, so a silent source clears them by not having them.
#[test]
fn a_silent_clip_is_not_judged_on_its_soundtrack() {
    let mut inspection = ordinary();
    inspection.audio = None;
    assert_eq!(VideoLimits::default().check(&inspection), Ok(()));
}

#[test]
fn oversized_metadata_is_refused() {
    let mut inspection = ordinary();
    inspection.metadata_bytes = 64 * 1024 * 1024;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("64 MiB of tags is too much");
    assert_eq!(error.limit, VideoLimit::MetadataBytes);
}

/// The reason the product is a limit of its own: 4K60 for three hours is
/// unremarkable in every dimension and is more decoding than any import should
/// start.
#[test]
fn the_product_is_refused_even_when_no_single_number_is() {
    let mut inspection = ordinary();
    inspection.width = 3840;
    inspection.height = 2160;
    inspection.frame_rate = 60.0;
    inspection.duration = 3.0 * 60.0 * 60.0;

    let limits = VideoLimits::default();
    let work = inspection.decode_work();
    assert!(
        inspection.width <= limits.max_width
            && inspection.height <= limits.max_height
            && inspection.pixels() <= limits.max_pixels
            && inspection.frame_rate <= limits.max_frame_rate
            && inspection.duration <= limits.max_duration,
        "every individual limit is cleared, which is what makes the product the only one left"
    );

    let error = limits
        .check(&inspection)
        .expect_err("the product is too large");
    assert_eq!(error.limit, VideoLimit::DecodeWork);
    assert_eq!(error.stated, work);
}

/// A NaN passes every `>` it is put through, so a source stating one would
/// clear each limit in turn. It is refused where it is read instead.
#[test]
fn a_source_stating_nothing_at_all_is_refused_rather_than_compared() {
    let mut inspection = ordinary();
    inspection.duration = f64::NAN;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("a duration that is not a number is not a duration");
    assert_eq!(error.limit, VideoLimit::Duration);

    let mut inspection = ordinary();
    inspection.frame_rate = f32::NAN;
    let error = VideoLimits::default()
        .check(&inspection)
        .expect_err("a rate that is not a number is not a rate");
    assert_eq!(error.limit, VideoLimit::FrameRate);
}

/// A container's claim about its picture size is not what the limits see, and
/// finding that out is worth a test rather than a comment. Reading the headers
/// parses the AV1 sequence header too, and the size coded there overrides the
/// track's `PixelWidth` -- so a file that states one size and carries another
/// is judged on the one a decoder would actually allocate for. Which is the
/// right way round: the claim is what an author can edit, the bitstream is
/// what the memory is spent on.
#[test]
fn a_container_that_misstates_its_size_is_judged_on_the_size_it_carries() {
    let mut bytes = WEBM.to_vec();
    bytes[pixel_width_value(WEBM)] = 200;

    let inspection = acacia_video_ffmpeg::inspect(&bytes).expect("the container still reads");
    assert_eq!(
        inspection.width, 64,
        "the coded size is what reaches the limits"
    );

    let limits = VideoLimits {
        max_width: 32,
        ..VideoLimits::default()
    };
    let error = limits
        .check(&inspection)
        .expect_err("64 is over a limit of 32");
    assert_eq!(error.limit, VideoLimit::Width);
    assert_eq!(error.stated, 64.0);
}
