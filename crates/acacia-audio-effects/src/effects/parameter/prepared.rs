use super::AudioEffectParameterValue;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

/// An admitted parameter update. Copies share immutable data until the final
/// control, queued command, or reclaimed command releases it.
#[derive(Clone, Debug)]
pub struct PreparedAudioEffectParameterValue(Value);

#[derive(Clone, Debug)]
enum Value {
    Float(f32),
    Integer(i32),
    Boolean(bool),
    Data(Arc<Data>),
}

#[derive(Debug)]
struct Data {
    bytes: Box<[u8]>,
    _storage: MemoryReservation,
}

impl PreparedAudioEffectParameterValue {
    /// Copy a value into admitted storage on the control thread.
    pub fn new(value: &AudioEffectParameterValue<'_>, memory: &AudioMemory) -> Result<Self, AudioError> {
        let value = match value {
            AudioEffectParameterValue::Float(value) => Value::Float(*value),
            AudioEffectParameterValue::Integer(value) => Value::Integer(*value),
            AudioEffectParameterValue::Boolean(value) => Value::Boolean(*value),
            AudioEffectParameterValue::Data(bytes) => {
                if bytes.len() > super::MAX_AUDIO_EFFECT_DATA_BYTES {
                    return Err(super::invalid("parameter data exceeds the maximum size"));
                }
                let storage = memory.reserve(
                    AudioMemoryCategory::Dsp,
                    (arc_storage_bytes::<Data>() + bytes.len()) as u64,
                )?;
                Value::Data(Arc::new(Data {
                    bytes: bytes.as_ref().into(),
                    _storage: storage,
                }))
            }
        };
        Ok(Self(value))
    }
}

impl PreparedAudioEffectParameterValue {
    pub fn borrowed(&self) -> AudioEffectParameterValue<'_> {
        match &self.0 {
            Value::Float(value) => AudioEffectParameterValue::Float(*value),
            Value::Integer(value) => AudioEffectParameterValue::Integer(*value),
            Value::Boolean(value) => AudioEffectParameterValue::Boolean(*value),
            Value::Data(data) => AudioEffectParameterValue::Data(std::borrow::Cow::Borrowed(&data.bytes)),
        }
    }

    pub fn float(&self) -> Option<f32> {
        crate::engine::float_value(&self.borrowed())
    }
}

impl From<f32> for PreparedAudioEffectParameterValue {
    fn from(value: f32) -> Self {
        Self(Value::Float(value))
    }
}

impl From<i32> for PreparedAudioEffectParameterValue {
    fn from(value: i32) -> Self {
        Self(Value::Integer(value))
    }
}

impl From<bool> for PreparedAudioEffectParameterValue {
    fn from(value: bool) -> Self {
        Self(Value::Boolean(value))
    }
}

pub trait PreparedAudioEffectParameterValueInternal: Sized {
    fn owns_data(&self) -> bool;
}

impl PreparedAudioEffectParameterValueInternal for PreparedAudioEffectParameterValue {
    fn owns_data(&self) -> bool {
        matches!(self.0, Value::Data(_))
    }
}
