use super::{requested_stream_buffer_size, should_retry_with_default, warm_callback_frames};

pub(super) fn build_selected<T>(
    selected: cpal::SupportedStreamConfig,
    frames: u32,
    mut default: impl FnMut() -> Result<cpal::SupportedStreamConfig, String>,
    mut build: impl FnMut(cpal::StreamConfig, cpal::SampleFormat, usize) -> Result<T, cpal::Error>,
) -> Result<(T, cpal::SupportedStreamConfig), String> {
    let mut attempt = |selected: cpal::SupportedStreamConfig| {
        let supported = *selected.buffer_size();
        let buffer = requested_stream_buffer_size(frames, supported);
        let config = cpal::StreamConfig {
            buffer_size: buffer,
            ..selected.config()
        };
        match build(
            config,
            selected.sample_format(),
            warm_callback_frames(buffer, supported),
        ) {
            Err(error) if should_retry_with_default(&error) => build(
                cpal::StreamConfig {
                    buffer_size: cpal::BufferSize::Default,
                    ..config
                },
                selected.sample_format(),
                warm_callback_frames(cpal::BufferSize::Default, supported),
            ),
            result => result,
        }
    };
    let error = match attempt(selected) {
        Ok(value) => return Ok((value, selected)),
        Err(error) => error,
    };
    if !matches!(
        error.kind(),
        cpal::ErrorKind::UnsupportedConfig | cpal::ErrorKind::DeviceNotAvailable
    ) {
        return Err(error.to_string());
    }
    let fallback = default().map_err(|fallback| {
        format!("{error}; reading the device's current format failed: {fallback}")
    })?;
    if fallback == selected {
        return Err(error.to_string());
    }
    let value = attempt(fallback).map_err(|fallback| {
        format!("{error}; the device's current format also failed: {fallback}")
    })?;
    eprintln!(
        "audio output could not open at {} Hz ({error}); using the device's current {} Hz format",
        selected.sample_rate(),
        fallback.sample_rate()
    );
    Ok((value, fallback))
}

#[cfg(test)]
#[path = "../tests/output/selection.rs"]
pub(crate) mod tests;
