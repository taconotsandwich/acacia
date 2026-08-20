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
    let (_tx, rx) = crossbeam_channel::unbounded();
    let (stream, clock) = AudioOutputStream::open(&AudioConfig::default(), rx)
        .expect("default audio output stream should open");
    let started = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(250));
    let dsp_seconds = clock.current_seconds();
    drop(stream);
    assert!(
        dsp_seconds > 0.0,
        "audio callback must advance the DSP clock"
    );
    assert!(
        dsp_seconds <= started.elapsed().as_secs_f64() * 4.0,
        "DSP clock advanced implausibly fast: {dsp_seconds:.3}s"
    );
    assert!(!audio_has_error());
}
