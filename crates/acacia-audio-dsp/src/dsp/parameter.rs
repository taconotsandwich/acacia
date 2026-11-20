use acacia_audio_core::AudioError;
use std::borrow::Cow;

pub(crate) mod prepared;
pub use prepared::PreparedDspValue;

/// Maximum copied data payload per parameter. Processors reserve their storage
/// when constructed; parameter updates must not allocate on the render thread.
pub const MAX_DSP_DATA_BYTES: usize = 65_536;
pub const MAX_DSP_PARAMETERS: usize = 64;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DspValue<'a> {
    Float(f32),
    Integer(i32),
    Boolean(bool),
    Data(Cow<'a, [u8]>),
}

impl DspValue<'_> {
    pub fn float(&self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    pub fn borrowed(&self) -> DspValue<'_> {
        match self {
            Self::Float(value) => DspValue::Float(*value),
            Self::Integer(value) => DspValue::Integer(*value),
            Self::Boolean(value) => DspValue::Boolean(*value),
            Self::Data(value) => DspValue::Data(Cow::Borrowed(value)),
        }
    }

    /// Copy borrowed data on the control thread before enqueuing an update.
    pub fn into_owned(self) -> DspValue<'static> {
        match self {
            Self::Float(value) => DspValue::Float(value),
            Self::Integer(value) => DspValue::Integer(value),
            Self::Boolean(value) => DspValue::Boolean(value),
            Self::Data(value) => DspValue::Data(Cow::Owned(value.into_owned())),
        }
    }
}

impl From<f32> for DspValue<'_> {
    fn from(value: f32) -> Self {
        Self::Float(value)
    }
}
impl From<i32> for DspValue<'_> {
    fn from(value: i32) -> Self {
        Self::Integer(value)
    }
}
impl From<bool> for DspValue<'_> {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}
impl<'a> From<&'a [u8]> for DspValue<'a> {
    fn from(value: &'a [u8]) -> Self {
        Self::Data(Cow::Borrowed(value))
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DspParamKind {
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
pub struct DspParam {
    pub name: Cow<'static, str>,
    pub kind: DspParamKind,
}

impl DspParam {
    pub const fn new(name: &'static str, min: f32, max: f32, default: f32) -> Self {
        Self {
            name: Cow::Borrowed(name),
            kind: DspParamKind::Float { min, max, default },
        }
    }

    pub const fn integer(name: &'static str, min: i32, max: i32, default: i32) -> Self {
        Self {
            name: Cow::Borrowed(name),
            kind: DspParamKind::Integer { min, max, default },
        }
    }

    pub const fn boolean(name: &'static str, default: bool) -> Self {
        Self {
            name: Cow::Borrowed(name),
            kind: DspParamKind::Boolean { default },
        }
    }

    pub const fn data(name: &'static str, max_bytes: usize, default: &'static [u8]) -> Self {
        Self {
            name: Cow::Borrowed(name),
            kind: DspParamKind::Data {
                max_bytes,
                default: Cow::Borrowed(default),
            },
        }
    }

    pub fn float_bounds(&self) -> Option<(f32, f32, f32)> {
        match self.kind {
            DspParamKind::Float { min, max, default } => Some((min, max, default)),
            _ => None,
        }
    }

    pub fn default_value(&self) -> DspValue<'_> {
        match &self.kind {
            DspParamKind::Float { default, .. } => DspValue::Float(*default),
            DspParamKind::Integer { default, .. } => DspValue::Integer(*default),
            DspParamKind::Boolean { default } => DspValue::Boolean(*default),
            DspParamKind::Data { default, .. } => DspValue::Data(Cow::Borrowed(default)),
        }
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if self.name.is_empty() || self.name.len() > 256 || self.name.contains('\0') {
            return Err(invalid(
                "parameter name must contain 1..256 bytes without NUL",
            ));
        }
        let valid = match &self.kind {
            DspParamKind::Float { min, max, default } => {
                min.is_finite()
                    && max.is_finite()
                    && default.is_finite()
                    && min <= default
                    && default <= max
            }
            DspParamKind::Integer { min, max, default } => min <= default && default <= max,
            DspParamKind::Boolean { .. } => true,
            DspParamKind::Data { max_bytes, default } => {
                *max_bytes <= MAX_DSP_DATA_BYTES && default.len() <= *max_bytes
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
    pub fn clamp<'a>(&self, value: DspValue<'a>) -> Result<DspValue<'a>, AudioError> {
        self.validate()?;
        match (&self.kind, value) {
            (DspParamKind::Float { min, max, .. }, DspValue::Float(value)) if value.is_finite() => {
                Ok(DspValue::Float(value.clamp(*min, *max)))
            }
            (DspParamKind::Integer { min, max, .. }, DspValue::Integer(value)) => {
                Ok(DspValue::Integer(value.clamp(*min, *max)))
            }
            (DspParamKind::Boolean { .. }, DspValue::Boolean(value)) => {
                Ok(DspValue::Boolean(value))
            }
            (DspParamKind::Data { max_bytes, .. }, DspValue::Data(value))
                if value.len() <= *max_bytes =>
            {
                Ok(DspValue::Data(value))
            }
            _ => Err(invalid(
                "parameter type mismatch, non-finite value, or oversized data",
            )),
        }
    }
}

pub fn validate_effect(effect: &dyn super::DspEffect) -> Result<(), AudioError> {
    let parameters = effect.params();
    if parameters.len() > MAX_DSP_PARAMETERS {
        return Err(invalid("too many effect parameters"));
    }
    for (index, parameter) in parameters.iter().enumerate() {
        parameter.validate()?;
        if parameters[..index]
            .iter()
            .any(|other| other.name == parameter.name)
        {
            return Err(invalid("duplicate parameter name"));
        }
        let value = effect
            .param(index)
            .ok_or_else(|| invalid("missing parameter value"))?;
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
