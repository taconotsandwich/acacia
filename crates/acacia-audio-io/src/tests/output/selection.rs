use super::*;

fn format(rate: u32) -> cpal::SupportedStreamConfig {
    cpal::SupportedStreamConfig::new(
        2,
        rate,
        cpal::SupportedBufferSize::Range { min: 128, max: 1024 },
        cpal::SampleFormat::F32,
    )
}

#[test]
fn a_working_requested_format_does_not_query_or_change_the_default() {
    let (stream, selected) = build_selected(
        format(48_000),
        512,
        || panic!("the primary configuration worked"),
        |config, _, frames| {
            assert_eq!(frames, 512);
            Ok(config)
        },
    )
    .unwrap();
    assert_eq!(selected, format(48_000));
    assert_eq!(stream.sample_rate, 48_000);
    assert_eq!(stream.buffer_size, cpal::BufferSize::Fixed(512));
}

#[test]
fn a_failed_rate_change_uses_the_current_device_rate() {
    let mut attempted = Vec::new();
    let (stream, selected) = build_selected(
        format(48_000),
        512,
        || Ok(format(24_000)),
        |config, _, _| {
            attempted.push((config.sample_rate, config.buffer_size));
            if config.sample_rate == 48_000 {
                Err(cpal::Error::with_message(
                    cpal::ErrorKind::DeviceNotAvailable,
                    "sample rate update timed out",
                ))
            } else {
                Ok(config)
            }
        },
    )
    .unwrap();
    assert_eq!(selected, format(24_000));
    assert_eq!(stream.sample_rate, 24_000);
    assert_eq!(
        attempted,
        [
            (48_000, cpal::BufferSize::Fixed(512)),
            (24_000, cpal::BufferSize::Fixed(512))
        ]
    );
}

#[test]
fn unsupported_fixed_buffer_retries_the_host_buffer_before_changing_rate() {
    let mut attempted = Vec::new();
    let (stream, selected) = build_selected(
        format(48_000),
        512,
        || panic!("the host buffer worked at the requested rate"),
        |config, _, _| {
            attempted.push(config.buffer_size);
            if config.buffer_size == cpal::BufferSize::Default {
                Ok(config)
            } else {
                Err(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig))
            }
        },
    )
    .unwrap();
    assert_eq!(stream.sample_rate, 48_000);
    assert_eq!(selected, format(48_000));
    assert_eq!(attempted, [cpal::BufferSize::Fixed(512), cpal::BufferSize::Default]);
}

#[test]
fn busy_devices_are_not_retried_as_a_rate_failure() {
    let result = build_selected::<()>(
        format(48_000),
        512,
        || panic!("a busy device cannot be fixed by changing rate"),
        |_, _, _| Err(cpal::Error::new(cpal::ErrorKind::DeviceBusy)),
    );
    assert!(result.is_err());
}

#[test]
fn the_same_current_rate_is_not_retried_after_a_device_failure() {
    let mut attempts = 0;
    let result = build_selected::<()>(
        format(48_000),
        512,
        || Ok(format(48_000)),
        |_, _, _| {
            attempts += 1;
            Err(cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable))
        },
    );
    assert!(result.is_err());
    assert_eq!(attempts, 1);
}

#[test]
fn both_failures_are_reported_when_the_current_rate_also_fails() {
    let result = build_selected::<()>(
        format(48_000),
        512,
        || Ok(format(24_000)),
        |config, _, _| {
            Err(cpal::Error::with_message(
                cpal::ErrorKind::DeviceNotAvailable,
                format!("cannot open {} Hz", config.sample_rate),
            ))
        },
    );
    let error = result.unwrap_err();
    assert!(matches!(error, OutputError::CurrentFormatOpenFailed { .. }), "{error}");
    assert!(error.to_string().contains("cannot open 48000 Hz"), "{error}");
    assert!(error.to_string().contains("cannot open 24000 Hz"), "{error}");
}

#[test]
fn fallback_preserves_the_new_sample_format_even_when_rate_is_unchanged() {
    let current =
        cpal::SupportedStreamConfig::new(2, 48_000, cpal::SupportedBufferSize::Unknown, cpal::SampleFormat::I32);
    let mut attempted = Vec::new();
    let (_, selected) = build_selected(
        format(48_000),
        512,
        || Ok(current),
        |_, sample_format, _| {
            attempted.push(sample_format);
            if sample_format == cpal::SampleFormat::I32 {
                Ok(())
            } else {
                Err(cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable))
            }
        },
    )
    .unwrap();
    assert_eq!(selected, current);
    assert_eq!(attempted, [cpal::SampleFormat::F32, cpal::SampleFormat::I32]);
}
