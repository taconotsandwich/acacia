use acacia_audio_core::AudioError;
use std::borrow::Cow;

pub(crate) mod prepared;
pub use prepared::PreparedAudioEffectParameterValue;

/// Maximum copied data payload per parameter. Processors reserve their storage
/// when constructed; parameter updates must not allocate on the render thread.
pub const MAX_AUDIO_EFFECT_DATA_BYTES: usize = 65_536;
pub const MAX_AUDIO_EFFECT_PARAMETERS: usize = 64;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AudioEffectParameterValue<'a> {
    Float(f32),
    Integer(i32),
    Boolean(bool),
    Data(Cow<'a, [u8]>),
}

impl AudioEffectParameterValue<'_> {
    #[doc(hidden)]
    pub fn float(&self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub fn borrowed(&self) -> AudioEffectParameterValue<'_> {
        match self {
            Self::Float(value) => AudioEffectParameterValue::Float(*value),
            Self::Integer(value) => AudioEffectParameterValue::Integer(*value),
            Self::Boolean(value) => AudioEffectParameterValue::Boolean(*value),
            Self::Data(value) => AudioEffectParameterValue::Data(Cow::Borrowed(value)),
        }
    }

    /// Copy borrowed data on the control thread before enqueuing an update.
    pub fn into_owned(self) -> AudioEffectParameterValue<'static> {
        match self {
            Self::Float(value) => AudioEffectParameterValue::Float(value),
            Self::Integer(value) => AudioEffectParameterValue::Integer(value),
            Self::Boolean(value) => AudioEffectParameterValue::Boolean(value),
            Self::Data(value) => AudioEffectParameterValue::Data(Cow::Owned(value.into_owned())),
        }
    }
}

impl From<f32> for AudioEffectParameterValue<'_> {
    fn from(value: f32) -> Self {
        Self::Float(value)
    }
}
impl From<i32> for AudioEffectParameterValue<'_> {
    fn from(value: i32) -> Self {
        Self::Integer(value)
    }
}
impl From<bool> for AudioEffectParameterValue<'_> {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}
impl<'a> From<&'a [u8]> for AudioEffectParameterValue<'a> {
    fn from(value: &'a [u8]) -> Self {
        Self::Data(Cow::Borrowed(value))
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AudioEffectParameterShape {
    Float {
        min: f32,
        max: f32,
        default: f32,
    },
    Integer {
        min: i32,
        max: i32,
        default: i32,
    },
    Boolean {
        default: bool,
    },
    Data {
        max_bytes: usize,
        default: Cow<'static, [u8]>,
    },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AudioEffectParameterInfo {
    pub name: Cow<'static, str>,
    pub shape: AudioEffectParameterShape,
}

impl AudioEffectParameterInfo {
    pub const fn new(name: &'static str, min: f32, max: f32, default: f32) -> Self {
        Self {
            name: Cow::Borrowed(name),
            shape: AudioEffectParameterShape::Float { min, max, default },
        }
    }

    #[doc(hidden)]
    pub const fn integer(name: &'static str, min: i32, max: i32, default: i32) -> Self {
        Self {
            name: Cow::Borrowed(name),
            shape: AudioEffectParameterShape::Integer { min, max, default },
        }
    }

    #[doc(hidden)]
    pub const fn boolean(name: &'static str, default: bool) -> Self {
        Self {
            name: Cow::Borrowed(name),
            shape: AudioEffectParameterShape::Boolean { default },
        }
    }

    #[doc(hidden)]
    pub const fn data(name: &'static str, max_bytes: usize, default: &'static [u8]) -> Self {
        Self {
            name: Cow::Borrowed(name),
            shape: AudioEffectParameterShape::Data {
                max_bytes,
                default: Cow::Borrowed(default),
            },
        }
    }

    #[doc(hidden)]
    pub fn float_bounds(&self) -> Option<(f32, f32, f32)> {
        match self.shape {
            AudioEffectParameterShape::Float { min, max, default } => Some((min, max, default)),
            _ => None,
        }
    }

    #[doc(hidden)]
    pub fn default_value(&self) -> AudioEffectParameterValue<'_> {
        match &self.shape {
            AudioEffectParameterShape::Float { default, .. } => AudioEffectParameterValue::Float(*default),
            AudioEffectParameterShape::Integer { default, .. } => AudioEffectParameterValue::Integer(*default),
            AudioEffectParameterShape::Boolean { default } => AudioEffectParameterValue::Boolean(*default),
            AudioEffectParameterShape::Data { default, .. } => AudioEffectParameterValue::Data(Cow::Borrowed(default)),
        }
    }

    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.name.is_empty() || self.name.len() > 256 || self.name.contains('\0') {
            return Err(invalid("parameter name must contain 1..256 bytes without NUL"));
        }
        let valid = match &self.shape {
            AudioEffectParameterShape::Float { min, max, default } => {
                min.is_finite() && max.is_finite() && default.is_finite() && min <= default && default <= max
            }
            AudioEffectParameterShape::Integer { min, max, default } => min <= default && default <= max,
            AudioEffectParameterShape::Boolean { .. } => true,
            AudioEffectParameterShape::Data { max_bytes, default } => {
                *max_bytes <= MAX_AUDIO_EFFECT_DATA_BYTES && default.len() <= *max_bytes
            }
        };
        if valid {
            Ok(())
        } else {
            Err(invalid("invalid parameter bounds or default"))
        }
    }

    /// Reject mismatched types and non-finite values; clamp numeric values to
    /// the descriptor bounds. Data is borrowed or moved without copying here.
    #[doc(hidden)]
    pub fn clamp<'a>(&self, value: AudioEffectParameterValue<'a>) -> Result<AudioEffectParameterValue<'a>, AudioError> {
        self.validate()?;
        match (&self.shape, value) {
            (AudioEffectParameterShape::Float { min, max, .. }, AudioEffectParameterValue::Float(value))
                if value.is_finite() =>
            {
                Ok(AudioEffectParameterValue::Float(value.clamp(*min, *max)))
            }
            (AudioEffectParameterShape::Integer { min, max, .. }, AudioEffectParameterValue::Integer(value)) => {
                Ok(AudioEffectParameterValue::Integer(value.clamp(*min, *max)))
            }
            (AudioEffectParameterShape::Boolean { .. }, AudioEffectParameterValue::Boolean(value)) => {
                Ok(AudioEffectParameterValue::Boolean(value))
            }
            (AudioEffectParameterShape::Data { max_bytes, .. }, AudioEffectParameterValue::Data(value))
                if value.len() <= *max_bytes =>
            {
                Ok(AudioEffectParameterValue::Data(value))
            }
            _ => Err(invalid("parameter type mismatch, non-finite value, or oversized data")),
        }
    }
}

pub fn validate_effect(effect: &dyn super::AudioEffectProcessor) -> Result<(), AudioError> {
    let parameters = effect.params();
    if parameters.len() > MAX_AUDIO_EFFECT_PARAMETERS {
        return Err(invalid("too many effect parameters"));
    }
    for (index, parameter) in parameters.iter().enumerate() {
        parameter.validate()?;
        if parameters[..index].iter().any(|other| other.name == parameter.name) {
            return Err(invalid("duplicate parameter name"));
        }
        let value = effect.param(index).ok_or_else(|| invalid("missing parameter value"))?;
        if parameter.clamp(value.borrowed())? != value {
            return Err(invalid("initial parameter value is outside its bounds"));
        }
    }
    Ok(())
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "effect parameter",
        reason,
    }
}
