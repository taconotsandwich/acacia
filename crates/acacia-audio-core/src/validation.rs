use crate::{AudioClip, AudioClipData, AudioError};

const MAX_SOURCE_CHANNELS: u16 = crate::MAX_AUDIO_CHANNELS as u16;
const MAX_RATE_RATIO: f32 = 4.0;

pub fn validate_clip(clip: &AudioClip, output_sample_rate: u32) -> Result<(), AudioError> {
    if !crate::engine::load_type_matches_data(clip) {
        return Err(AudioError::InvalidClipMetadata);
    }
    validate_render_format(clip.sample_rate, clip.channels, output_sample_rate)?;
    if let AudioClipData::Buffer(data) = &clip.data {
        let channels = usize::from(clip.channels);
        if data.len() % channels != 0 {
            return Err(AudioError::InvalidClipMetadata);
        }
    }
    Ok(())
}

pub fn validate_render_format(sample_rate: u32, channels: u16, output_sample_rate: u32) -> Result<(), AudioError> {
    if channels == 0 || sample_rate == 0 {
        return Err(AudioError::InvalidClipMetadata);
    }
    if channels > MAX_SOURCE_CHANNELS {
        return Err(AudioError::TooManyChannels {
            channels,
            max_channels: MAX_SOURCE_CHANNELS,
        });
    }
    let ratio = f64::from(sample_rate) / f64::from(output_sample_rate.max(1));
    if ratio > f64::from(MAX_RATE_RATIO) {
        return Err(AudioError::SampleRateRatioExceeded {
            ratio,
            max_ratio: MAX_RATE_RATIO,
        });
    }
    Ok(())
}

pub fn invalid(message: impl Into<String>) -> AudioError {
    AudioError::InvalidEvent(message.into())
}

pub fn non_empty(field: &str, value: &str) -> Result<(), AudioError> {
    if value.is_empty() {
        return Err(invalid(format!("{field}: must not be empty")));
    }
    Ok(())
}

pub fn unit_range(field: &str, value: f32) -> Result<(), AudioError> {
    if !(0.0..=1.0).contains(&value) {
        return Err(invalid(format!("{field}: {value} must be between 0 and 1")));
    }
    Ok(())
}

/// Refuse an argument named `name` unless `holds`.
pub fn require(holds: bool, name: &'static str, reason: &'static str) -> Result<(), AudioError> {
    holds.then_some(()).ok_or(AudioError::InvalidParameter { name, reason })
}

pub fn require_text(name: &'static str, value: &str) -> Result<(), AudioError> {
    require(!value.is_empty(), name, "must not be empty")
}

pub fn require_unit_range(name: &'static str, value: f32) -> Result<(), AudioError> {
    require((0.0..=1.0).contains(&value), name, "must be between 0 and 1")
}

pub fn require_non_negative(name: &'static str, value: f32) -> Result<(), AudioError> {
    require(
        value.is_finite() && value >= 0.0,
        name,
        "must be finite and not negative",
    )
}

pub fn require_finite(name: &'static str, value: f32) -> Result<(), AudioError> {
    require(value.is_finite(), name, "must be finite")
}

pub fn nested_field(prefix: &str, result: Result<(), AudioError>) -> Result<(), AudioError> {
    result.map_err(|error| match error {
        AudioError::InvalidEvent(message) => AudioError::InvalidEvent(format!("{prefix}.{message}")),
        AudioError::InvalidParameter { name, reason } => AudioError::InvalidEvent(format!("{prefix}.{name}: {reason}")),
        other => other,
    })
}

#[cfg(test)]
#[path = "tests/validation.rs"]
mod tests;
