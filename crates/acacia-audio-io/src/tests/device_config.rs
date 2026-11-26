use super::*;

#[test]
fn invalid_device_formats_do_not_reach_pcm_conversion() {
    for (channels, rate, format) in [
        (0, 48_000, SampleFormat::F32),
        (65, 48_000, SampleFormat::F32),
        (2, 0, SampleFormat::F32),
        (2, 48_000, SampleFormat::DsdU32),
    ] {
        let default =
            SupportedStreamConfig::new(channels, rate, cpal::SupportedBufferSize::Unknown, format);
        assert!(select_stream_config(48_000, default, &[]).is_none());
    }
}

#[test]
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
fn integer_only_device_selects_the_requested_rate_and_default_is_valid_without_ranges() {
    let default = SupportedStreamConfig::new(
        2,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        SampleFormat::I24,
    );
    let supported = [SupportedStreamConfigRange::new(
        2,
        44_100,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        SampleFormat::I24,
    )];
    let selected = select_stream_config(44_100, default, &supported).unwrap();
    assert_eq!(selected.sample_format(), SampleFormat::I24);
    assert_eq!(selected.sample_rate(), 44_100);
    assert_eq!(select_stream_config(44_100, default, &[]), Some(default));
}

#[test]
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
fn reopening_preserves_channel_count_before_preferring_float_samples() {
    let default = SupportedStreamConfig::new(
        2,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        SampleFormat::F32,
    );
    let supported = [SupportedStreamConfigRange::new(
        6,
        48_000,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        SampleFormat::I32,
    )];
    let selected = config_at_rate(48_000, 6, default, &supported).unwrap();
    assert_eq!(selected.channels(), 6);
    assert_eq!(selected.sample_format(), SampleFormat::I32);
}
