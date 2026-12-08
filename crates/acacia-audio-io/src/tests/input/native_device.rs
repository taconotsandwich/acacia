use super::*;

fn stream_config(buffer_size: cpal::BufferSize) -> cpal::StreamConfig {
    cpal::StreamConfig {
        channels: 1,
        sample_rate: 48_000,
        buffer_size,
    }
}

#[test]
fn retryable_backend_error_with_fixed_buffer_retries_once_with_default_buffer() {
    let mut config = stream_config(cpal::BufferSize::Fixed(256));
    let mut attempts = Vec::new();
    let result = open_with_default_retry(&mut config, |attempt| {
        attempts.push(attempt.buffer_size);
        if attempts.len() == 1 {
            Err(OpenError::Backend(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)))
        } else {
            Ok(42_usize)
        }
    });
    assert_eq!(result.unwrap(), 42);
    assert_eq!(attempts, [cpal::BufferSize::Fixed(256), cpal::BufferSize::Default]);
    assert_eq!(config.buffer_size, cpal::BufferSize::Default);

    let mut config = stream_config(cpal::BufferSize::Fixed(512));
    let mut attempts = Vec::new();
    let result = open_with_default_retry::<usize>(&mut config, |attempt| {
        attempts.push(attempt.buffer_size);
        Err(OpenError::Backend(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)))
    });
    assert!(result.is_err());
    assert_eq!(attempts, [cpal::BufferSize::Fixed(512), cpal::BufferSize::Default]);
}

#[test]
fn non_retryable_error_with_fixed_buffer_does_not_retry() {
    let mut config = stream_config(cpal::BufferSize::Fixed(256));
    let mut attempts = Vec::new();
    let result = open_with_default_retry::<usize>(&mut config, |attempt| {
        attempts.push(attempt.buffer_size);
        Err(OpenError::Backend(cpal::Error::new(cpal::ErrorKind::DeviceBusy)))
    });
    assert!(result.is_err());
    assert_eq!(attempts, [cpal::BufferSize::Fixed(256)]);
    assert_eq!(config.buffer_size, cpal::BufferSize::Fixed(256));

    let mut config = stream_config(cpal::BufferSize::Fixed(256));
    let mut attempts = Vec::new();
    let result = open_with_default_retry::<usize>(&mut config, |attempt| {
        attempts.push(attempt.buffer_size);
        Err(OpenError::Preparation(AudioError::InvalidParameter {
            name: "test",
            reason: "rejected",
        }))
    });
    assert!(matches!(result, Err(AudioError::InvalidParameter { name: "test", .. })));
    assert_eq!(attempts, [cpal::BufferSize::Fixed(256)]);
    assert_eq!(config.buffer_size, cpal::BufferSize::Fixed(256));
}

#[test]
fn retryable_backend_error_with_default_buffer_does_not_retry() {
    let mut config = stream_config(cpal::BufferSize::Default);
    let mut attempts = Vec::new();
    let result = open_with_default_retry::<usize>(&mut config, |attempt| {
        attempts.push(attempt.buffer_size);
        Err(OpenError::Backend(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)))
    });
    assert!(result.is_err());
    assert_eq!(attempts, [cpal::BufferSize::Default]);
    assert_eq!(config.buffer_size, cpal::BufferSize::Default);
}
