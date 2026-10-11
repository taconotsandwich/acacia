use super::AudioProcessorRegistry;
use crate::memory::{MemoryReservation, arc_storage_bytes};
use crate::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{Arc, Mutex, MutexGuard};

struct Shared {
    registry: Mutex<AudioProcessorRegistry>,
    _storage: MemoryReservation,
}

/// The runtime's processor registrations, shared by playback, buses and scripting.
#[derive(Clone)]
pub struct AudioProcessors(Arc<Shared>);

impl acacia_ecs::Resource for AudioProcessors {}

impl AudioProcessors {
    pub fn new(memory: &AudioMemory) -> Result<Self, AudioError> {
        let storage = memory.reserve(
            AudioMemoryCategory::Dsp,
            arc_storage_bytes::<Shared>() as u64,
        )?;
        Ok(Self(Arc::new(Shared {
            registry: Mutex::new(AudioProcessorRegistry::default()),
            _storage: storage,
        })))
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn dsp(&self, name: &str) -> Result<super::NativeDspFactory, AudioError> {
        let registry = self.lock();
        let id = registry
            .find(name)
            .ok_or_else(|| super::invalid("unknown or unregistered processor"))?;
        registry.get(id)?.dsp().cloned()
    }

    /// Hold this guard only on the control thread, outside processor callbacks.
    pub fn lock(&self) -> MutexGuard<'_, AudioProcessorRegistry> {
        self.0.registry.lock().expect("audio processor registry")
    }
}

#[cfg(test)]
#[path = "../tests/processor/shared.rs"]
mod tests;
