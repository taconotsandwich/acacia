use super::{OutputError, requested_stream_buffer_size, should_retry_with_default, warm_callback_frames};

pub(super) fn build_selected<T>(
    selected: cpal::SupportedStreamConfig,
    frames: u32,
    mut default: impl FnMut() -> Result<cpal::SupportedStreamConfig, OutputError>,
    mut build: impl FnMut(cpal::StreamConfig, cpal::SampleFormat, usize) -> Result<T, cpal::Error>,
) -> Result<(T, cpal::SupportedStreamConfig), OutputError> {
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
        return Err(OutputError::Stream(error));
    }
    let fallback = match default() {
        Ok(fallback) => fallback,
        Err(fallback) => {
            return Err(OutputError::CurrentFormatReadFailed {
                primary: error,
                fallback: Box::new(fallback),
            });
        }
    };
    if fallback == selected {
        return Err(OutputError::Stream(error));
    }
    let value = match attempt(fallback) {
        Ok(value) => value,
        Err(fallback) => {
            return Err(OutputError::CurrentFormatOpenFailed {
                primary: error,
                fallback,
            });
        }
    };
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
