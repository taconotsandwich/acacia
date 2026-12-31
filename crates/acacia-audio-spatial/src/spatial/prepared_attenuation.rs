use crate::spatial::attenuation::{AttenuationModelInternal, AudioAttenuationPoint};
use acacia_audio_core::memory::AudioMemoryInternal;
use std::{ops::Deref, sync::Arc};

use crate::AudioAttenuationMode;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Debug)]
struct Shared {
    model: AudioAttenuationMode,
    _storage: MemoryReservation,
}

#[derive(Clone, Debug)]
enum Storage {
    Inline(AudioAttenuationMode),
    Shared(Arc<Shared>),
}

/// Immutable attenuation admitted before it enters control or render storage.
#[derive(Clone, Debug)]
pub struct PreparedAttenuation(Storage);

impl PreparedAttenuation {
    pub fn new(model: AudioAttenuationMode, memory: &AudioMemory) -> Result<Self, AudioError> {
        let bytes = match &model {
            AudioAttenuationMode::Custom { curve } => curve.capacity() * size_of::<AudioAttenuationPoint>(),
            _ => 0,
        };
        Self::build(bytes, memory, || model)
    }

    pub fn copy(model: &AudioAttenuationMode, memory: &AudioMemory) -> Result<Self, AudioError> {
        Self::build(model.copy_storage_bytes(), memory, || model.clone())
    }

    fn build(
        bytes: usize,
        memory: &AudioMemory,
        create: impl FnOnce() -> AudioAttenuationMode,
    ) -> Result<Self, AudioError> {
        if bytes == 0 {
            return Ok(Self(Storage::Inline(create())));
        }
        let bytes = bytes
            .checked_add(arc_storage_bytes::<Shared>())
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(AudioError::InvalidParameter {
                name: "attenuation storage",
                reason: "capacity exceeds the addressable range",
            })?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Self(Storage::Shared(Arc::new(Shared {
            model: create(),
            _storage: storage,
        }))))
    }
}

impl Default for PreparedAttenuation {
    fn default() -> Self {
        Self(Storage::Inline(AudioAttenuationMode::default()))
    }
}

impl AsRef<AudioAttenuationMode> for PreparedAttenuation {
    fn as_ref(&self) -> &AudioAttenuationMode {
        match &self.0 {
            Storage::Inline(model) => model,
            Storage::Shared(shared) => &shared.model,
        }
    }
}

impl Deref for PreparedAttenuation {
    type Target = AudioAttenuationMode;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl PartialEq for PreparedAttenuation {
    fn eq(&self, other: &Self) -> bool {
        self.as_ref() == other.as_ref()
    }
}

impl PartialEq<AudioAttenuationMode> for PreparedAttenuation {
    fn eq(&self, other: &AudioAttenuationMode) -> bool {
        self.as_ref() == other
    }
}

impl serde::Serialize for PreparedAttenuation {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_ref().serialize(serializer)
    }
}

#[cfg(test)]
#[path = "../tests/spatial/attenuation/memory.rs"]
mod tests;
