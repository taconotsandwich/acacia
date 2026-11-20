use crate::AudioError;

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

pub fn nested_field(prefix: &str, result: Result<(), AudioError>) -> Result<(), AudioError> {
    result.map_err(|error| match error {
        AudioError::InvalidEvent(message) => {
            AudioError::InvalidEvent(format!("{prefix}.{message}"))
        }
        AudioError::InvalidParameter { name, reason } => {
            AudioError::InvalidEvent(format!("{prefix}.{name}: {reason}"))
        }
        other => other,
    })
}
