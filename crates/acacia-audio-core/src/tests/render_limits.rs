use super::*;

fn limits(max_rate_ratio: f32, max_playback_rate: f32) -> RenderLimits {
    RenderLimits {
        max_rate_ratio,
        max_playback_rate,
        ..RenderLimits::new(256, 2)
    }
}

#[test]
fn normalized_keeps_finite_positive_rates_inside_their_bounds() {
    let normalized = limits(2.0, 0.5).normalized();
    assert_eq!(normalized.max_rate_ratio, 2.0);
    assert_eq!(normalized.max_playback_rate, 0.5);
    let clamped = limits(8.0, 0.01).normalized();
    assert_eq!(clamped.max_rate_ratio, 4.0);
    assert_eq!(clamped.max_playback_rate, 1.0 / 16.0);
    assert_eq!(limits(1.0, 16.0).normalized().max_playback_rate, 4.0);
}

#[test]
fn normalized_replaces_zero_negative_and_non_finite_rates_with_the_default() {
    for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let normalized = limits(invalid, invalid).normalized();
        assert_eq!(normalized.max_rate_ratio, 4.0, "{invalid}");
        assert_eq!(normalized.max_playback_rate, 4.0, "{invalid}");
    }
}

#[test]
fn normalized_clamps_frames_and_channel_counts() {
    let normalized = RenderLimits {
        max_frames: 0,
        out_channels: 0,
        max_source_channels: 0,
        ..RenderLimits::new(1, 1)
    }
    .normalized();
    assert_eq!(
        (
            normalized.max_frames,
            normalized.out_channels,
            normalized.max_source_channels
        ),
        (1, 1, 1)
    );
    let wide = RenderLimits {
        out_channels: 100,
        max_source_channels: 100,
        ..RenderLimits::new(64, 2)
    }
    .normalized();
    assert_eq!(wide.out_channels, crate::MAX_AUDIO_CHANNELS);
    assert_eq!(usize::from(wide.max_source_channels), crate::MAX_AUDIO_CHANNELS);
}

#[test]
fn capacities_cover_a_block_and_the_filter_lookahead_of_every_source_channel() {
    let limits = RenderLimits {
        max_source_channels: 2,
        max_rate_ratio: 2.0,
        max_playback_rate: 1.5,
        ..RenderLimits::new(100, 6)
    };
    assert_eq!(limits.sample_capacity(), 600);
    let frames = 300 + crate::resample::MAX_FILTER_LOOKAHEAD + 1;
    assert_eq!(limits.decoded_capacity(), frames * 2);
}
