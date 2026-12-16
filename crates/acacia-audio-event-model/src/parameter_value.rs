use acacia_audio_core::AudioError;
use acacia_audio_mixer::{
    event::parameter::AudioEventParameterFlags, event::parameter::AudioEventParameterInfo,
    event::parameter::ParameterKind,
};

#[derive(Debug, Clone)]
pub struct ParameterValue {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
}

impl ParameterValue {
    pub fn new(definition: &AudioEventParameterInfo) -> Self {
        let value = match definition.kind {
            ParameterKind::Continuous { default, .. } => default,
            ParameterKind::Discrete { default, .. } => default as f32,
            ParameterKind::Labeled { default, .. } => default as f32,
        };
        Self {
            value,
            target: value,
            velocity: 1.0,
        }
    }

    pub fn set(&mut self, definition: &AudioEventParameterInfo, value: f32) -> Result<(), AudioError> {
        if definition.flags.contains(AudioEventParameterFlags::READ_ONLY) {
            return Err(invalid("parameter is read-only"));
        }
        self.target = normalize(&definition.kind, value)?;
        if !definition.flags.contains(AudioEventParameterFlags::VELOCITY) {
            self.value = self.target;
        }
        Ok(())
    }

    pub fn advance(&mut self, seconds: f32) {
        let distance = self.velocity * seconds.max(0.0);
        self.value += (self.target - self.value).clamp(-distance, distance);
    }

    pub fn read(&self, kind: &ParameterKind) -> f32 {
        match kind {
            ParameterKind::Continuous { .. } => self.value,
            _ => self.value.round(),
        }
    }
}

pub fn normalize(kind: &ParameterKind, value: f32) -> Result<f32, AudioError> {
    if !value.is_finite() {
        return Err(invalid("parameter must be finite"));
    }
    Ok(match kind {
        ParameterKind::Continuous { min, max, .. } => value.clamp(*min, *max),
        ParameterKind::Discrete { min, max, .. } => value.round().clamp(*min as f32, *max as f32),
        ParameterKind::Labeled { labels, .. } => value.round().clamp(0.0, (labels.len() - 1) as f32),
    })
}

pub fn label_index(kind: &ParameterKind, label: &str) -> Result<f32, AudioError> {
    let ParameterKind::Labeled { labels, .. } = kind else {
        return Err(invalid("parameter has no labels"));
    };
    labels
        .iter()
        .position(|candidate| candidate == label)
        .map(|index| index as f32)
        .ok_or_else(|| invalid("unknown parameter label"))
}

pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name: "event", reason }
}

#[cfg(test)]
#[path = "tests/parameter_value.rs"]
pub(crate) mod tests;
