use super::*;
use crate::engine::AudioClipInternal;
use crate::{AudioClipLoadType, AudioCodec};

fn stereo(samples: usize) -> AudioClip {
    let frames = samples as u64 / 2;
    AudioClip::buffered(vec![0.0; samples].into(), 48_000, 2, frames, frames as f64 / 48_000.0)
}

#[test]
fn a_clip_whose_load_type_matches_its_whole_frames_is_valid() {
    assert!(validate_clip(&stereo(8), 48_000).is_ok());
    let streaming = crate::engine::streaming_clip("music.ogg".into(), AudioCodec::Vorbis, 44_100, 2, 0, 0.0);
    assert!(validate_clip(&streaming, 48_000).is_ok());
}

#[test]
fn a_clip_with_a_mismatched_load_type_or_a_partial_frame_is_invalid() {
    let mismatched = AudioClip {
        load_type: AudioClipLoadType::Streaming,
        ..stereo(8)
    };
    assert!(matches!(
        validate_clip(&mismatched, 48_000),
        Err(AudioError::InvalidClipMetadata)
    ));
    assert!(matches!(
        validate_clip(&stereo(7), 48_000),
        Err(AudioError::InvalidClipMetadata)
    ));
    assert!(matches!(
        validate_clip(&stereo(8), 11_999),
        Err(AudioError::SampleRateRatioExceeded { .. })
    ));
}

#[test]
fn render_formats_need_channels_a_rate_and_a_bounded_rate_ratio() {
    assert!(validate_render_format(192_000, 64, 48_000).is_ok());
    for (rate, channels) in [(0, 2), (48_000, 0)] {
        assert!(matches!(
            validate_render_format(rate, channels, 48_000),
            Err(AudioError::InvalidClipMetadata)
        ));
    }
    assert!(matches!(
        validate_render_format(48_000, 65, 48_000),
        Err(AudioError::TooManyChannels {
            channels: 65,
            max_channels: 64
        })
    ));
    assert!(matches!(
        validate_render_format(192_001, 2, 48_000),
        Err(AudioError::SampleRateRatioExceeded { max_ratio, .. }) if max_ratio == 4.0
    ));
    assert!(validate_render_format(4, 2, 0).is_ok());
    assert!(validate_render_format(5, 2, 0).is_err());
}
