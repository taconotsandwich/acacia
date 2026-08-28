use super::*;

#[test]
fn requested_buffer_size_uses_and_clamps_reported_range() {
    let supported = cpal::SupportedBufferSize::Range {
        min: 128,
        max: 1024,
    };

    assert_eq!(
        requested_stream_buffer_size(512, supported),
        cpal::BufferSize::Fixed(512)
    );
    assert_eq!(
        requested_stream_buffer_size(0, supported),
        cpal::BufferSize::Fixed(128)
    );
    assert_eq!(
        requested_stream_buffer_size(4096, supported),
        cpal::BufferSize::Fixed(1024)
    );
}

#[test]
fn requested_buffer_size_honors_jack_singleton_range() {
    assert_eq!(
        requested_stream_buffer_size(
            512,
            cpal::SupportedBufferSize::Range {
                min: 1024,
                max: 1024,
            },
        ),
        cpal::BufferSize::Fixed(1024)
    );
}

#[test]
fn requested_buffer_size_optimistically_uses_fixed_when_unknown() {
    assert_eq!(
        requested_stream_buffer_size(0, cpal::SupportedBufferSize::Unknown),
        cpal::BufferSize::Fixed(1)
    );
    assert_eq!(
        requested_stream_buffer_size(512, cpal::SupportedBufferSize::Unknown),
        cpal::BufferSize::Fixed(512)
    );
}

#[test]
fn requested_f32_sample_rate_prefers_the_default_channel_count() {
    let default = cpal::SupportedStreamConfig::new(
        2,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::F32,
    );
    let supported = [
        cpal::SupportedStreamConfigRange::new(
            2,
            44_100,
            44_100,
            cpal::SupportedBufferSize::Unknown,
            cpal::SampleFormat::I16,
        ),
        cpal::SupportedStreamConfigRange::new(
            1,
            44_100,
            44_100,
            cpal::SupportedBufferSize::Range { min: 64, max: 512 },
            cpal::SampleFormat::F32,
        ),
        cpal::SupportedStreamConfigRange::new(
            2,
            44_100,
            48_000,
            cpal::SupportedBufferSize::Range {
                min: 128,
                max: 1024,
            },
            cpal::SampleFormat::F32,
        ),
    ];

    let selected = select_f32_output_config(44_100, default, &supported)
        .expect("an advertised f32 configuration should be selected");

    assert_eq!(selected.sample_rate(), 44_100);
    assert_eq!(selected.channels(), 2);
    assert_eq!(
        *selected.buffer_size(),
        cpal::SupportedBufferSize::Range {
            min: 128,
            max: 1024,
        }
    );
}

#[test]
fn unsupported_requested_sample_rate_uses_the_f32_device_default() {
    let default = cpal::SupportedStreamConfig::new(
        2,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::F32,
    );
    let supported = [cpal::SupportedStreamConfigRange::new(
        2,
        44_100,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::F32,
    )];

    assert_eq!(
        select_f32_output_config(96_000, default, &supported),
        Some(default)
    );
}

#[test]
fn non_f32_device_default_falls_back_to_f32_at_the_default_rate() {
    let default = cpal::SupportedStreamConfig::new(
        2,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::I16,
    );
    let supported = [cpal::SupportedStreamConfigRange::new(
        2,
        44_100,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::F32,
    )];

    let selected = select_f32_output_config(96_000, default, &supported)
        .expect("the f32 configuration at the default rate should be selected");

    assert_eq!(selected.sample_rate(), default.sample_rate());
    assert_eq!(selected.sample_format(), cpal::SampleFormat::F32);
}

#[test]
fn selection_fails_when_the_device_reports_no_usable_f32_configuration() {
    let default = cpal::SupportedStreamConfig::new(
        2,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::I16,
    );
    let supported = [cpal::SupportedStreamConfigRange::new(
        2,
        44_100,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::I16,
    )];

    assert_eq!(select_f32_output_config(44_100, default, &supported), None);
}

#[test]
fn only_unsupported_config_retries_with_default() {
    assert!(should_retry_with_default(&cpal::Error::new(
        cpal::ErrorKind::UnsupportedConfig
    )));
    assert!(!should_retry_with_default(&cpal::Error::new(
        cpal::ErrorKind::DeviceBusy
    )));
}

#[test]
fn warm_callback_capacity_is_exact_for_fixed_and_capped_for_default() {
    let unbounded = cpal::SupportedBufferSize::Range {
        min: 1,
        max: u32::MAX,
    };
    assert_eq!(
        warm_callback_frames(cpal::BufferSize::Fixed(8192), unbounded),
        8192
    );
    assert_eq!(
        warm_callback_frames(cpal::BufferSize::Default, unbounded),
        FALLBACK_MAX_CALLBACK_FRAMES
    );
    assert_eq!(
        warm_callback_frames(
            cpal::BufferSize::Default,
            cpal::SupportedBufferSize::Unknown,
        ),
        FALLBACK_MAX_CALLBACK_FRAMES
    );
}

#[test]
#[ignore = "requires a real default audio output device"]
fn audio_output_device_smoke_opens_default_stream() {
    probe_default_audio_output_device().expect("default audio output device should be usable");
}

#[test]
#[ignore = "requires a real default audio output device supporting 44100 Hz f32 output"]
fn audio_output_device_smoke_honors_requested_sample_rate() {
    let config = AudioConfig {
        sample_rate: AUDIO_OUTPUT_PROBE_SAMPLE_RATE,
        ..AudioConfig::default()
    };
    let (_command_tx, command_rx) = crossbeam_channel::unbounded();
    let (stream, clock) = AudioOutputStream::open(&config, command_rx)
        .expect("44100 Hz default audio output stream should open");

    assert_eq!(clock.sample_rate(), config.sample_rate);
    drop(stream);
}
