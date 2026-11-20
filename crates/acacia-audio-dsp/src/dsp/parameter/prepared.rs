use super::DspValue;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

/// An admitted parameter update. Copies share immutable data until the final
/// control, queued command, or reclaimed command releases it.
#[derive(Clone, Debug)]
pub struct PreparedDspValue(Value);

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

impl DspValue<'_> {
    pub fn prepare(&self, memory: &AudioMemory) -> Result<PreparedDspValue, AudioError> {
        let value = match self {
            Self::Float(value) => Value::Float(*value),
            Self::Integer(value) => Value::Integer(*value),
            Self::Boolean(value) => Value::Boolean(*value),
            Self::Data(bytes) => {
                if bytes.len() > super::MAX_DSP_DATA_BYTES {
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
        Ok(PreparedDspValue(value))
    }
}

impl PreparedDspValue {
    pub fn borrowed(&self) -> DspValue<'_> {
        match &self.0 {
            Value::Float(value) => DspValue::Float(*value),
            Value::Integer(value) => DspValue::Integer(*value),
            Value::Boolean(value) => DspValue::Boolean(*value),
            Value::Data(data) => DspValue::Data(std::borrow::Cow::Borrowed(&data.bytes)),
        }
    }

    pub fn float(&self) -> Option<f32> {
        self.borrowed().float()
    }
}

impl From<f32> for PreparedDspValue {
    fn from(value: f32) -> Self {
        Self(Value::Float(value))
    }
}

impl From<i32> for PreparedDspValue {
    fn from(value: i32) -> Self {
        Self(Value::Integer(value))
    }
}

impl From<bool> for PreparedDspValue {
    fn from(value: bool) -> Self {
        Self(Value::Boolean(value))
    }
}

pub trait PreparedDspValueInternal: Sized {
    fn owns_data(&self) -> bool;
}

impl PreparedDspValueInternal for PreparedDspValue {
    fn owns_data(&self) -> bool {
        matches!(self.0, Value::Data(_))
    }
}
