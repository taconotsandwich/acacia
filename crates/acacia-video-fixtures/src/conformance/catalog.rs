use std::sync::Arc;

use acacia_video::{DecodeRequest, MemorySource, VideoCodec, VideoContainer, VideoSource};

use super::ConformanceFixture;

/// The committed media directory, reached from this crate rather than copied.
///
/// The fixtures and their references live beside the decoder that ships them
/// and are covered by that directory's provenance manifest. Including them
/// from here rather than duplicating them is what keeps one manifest
/// authoritative for both crates.
macro_rules! media {
    ($file:literal) => {
        include_bytes!(concat!("../../../acacia-video/src/decode/fixtures/", $file))
    };
}

macro_rules! fixture {
    ($file:literal, $reference:literal, $width:literal, $height:literal) => {{
        const MEDIA: &[u8] = media!($file);
        const REFERENCE: &[u8] = include_bytes!(concat!(
            "../../../acacia-video/src/decode/fixtures/references/",
            $reference
        ));
        let source: Arc<dyn VideoSource> = MemorySource::new(MEDIA);
        ConformanceFixture::new(
            $file,
            source,
            DecodeRequest::new(VideoCodec::Av1, VideoContainer::WebM, $width, $height),
            REFERENCE,
        )
    }};
}

macro_rules! rejecting_fixture {
    ($file:literal, $width:literal, $height:literal) => {{
        const MEDIA: &[u8] = media!($file);
        let source: Arc<dyn VideoSource> = MemorySource::new(MEDIA);
        ConformanceFixture::rejecting(
            $file,
            source,
            DecodeRequest::new(VideoCodec::Av1, VideoContainer::WebM, $width, $height),
        )
    }};
}

/// Return every committed fixture, and what a conforming backend owes each.
///
/// The list covers the whole manifest rather than the decodable part of it.
/// Media the reference decoder refuses -- oversized container metadata,
/// truncated, and structurally damaged -- is conformance evidence too: a
/// backend that decodes it is producing pictures no other backend in the
/// engine can reproduce, and that is exactly the divergence a suite exists to
/// catch.
pub fn committed_fixtures() -> Vec<ConformanceFixture> {
    vec![
        fixture!("silent.webm", "silent.acvr", 64, 64),
        fixture!(
            "variable_frame_rate.webm",
            "variable_frame_rate.acvr",
            64,
            64
        ),
        fixture!(
            "reordered_presentation.webm",
            "reordered_presentation.acvr",
            64,
            64
        ),
        fixture!("long_gop.webm", "long_gop.acvr", 64, 64),
        fixture!("rotated.webm", "rotated.acvr", 64, 64),
        fixture!("non_square_pixels.webm", "non_square_pixels.acvr", 64, 64),
        fixture!(
            "dynamic_resolution.webm",
            "dynamic_resolution.acvr",
            128,
            128
        ),
        fixture!(
            "audio_leading_video.webm",
            "audio_leading_video.acvr",
            64,
            64
        ),
        fixture!(
            "audio_trailing_video.webm",
            "audio_trailing_video.acvr",
            64,
            64
        ),
        fixture!("mono_audio.webm", "mono_audio.acvr", 64, 64),
        fixture!("stereo_audio.webm", "stereo_audio.acvr", 64, 64),
        fixture!("surround_5_1_audio.webm", "surround_5_1_audio.acvr", 64, 64),
        fixture!("limited_range.webm", "limited_range.acvr", 64, 64),
        fixture!("full_range.webm", "full_range.acvr", 64, 64),
        fixture!("bt601_primaries.webm", "bt601_primaries.acvr", 64, 64),
        fixture!("bt709_primaries.webm", "bt709_primaries.acvr", 64, 64),
        fixture!(
            "hardware_decode_256.webm",
            "hardware_decode_256.acvr",
            256,
            256
        ),
        rejecting_fixture!("oversized_metadata.webm", 64, 64),
        rejecting_fixture!("truncated.webm", 64, 64),
        rejecting_fixture!("damaged.webm", 64, 64),
    ]
}
