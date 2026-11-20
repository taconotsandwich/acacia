use super::AudioProcessorRegistry;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{Arc, Mutex, MutexGuard};
test_access! {

struct Shared {
#[cfg(feature="test-support")]
    pub registry: Mutex<AudioProcessorRegistry>,
#[cfg(not(feature="test-support"))]
    registry: Mutex<AudioProcessorRegistry>,
    _storage: MemoryReservation,
}
}

/// The runtime's processor registrations, shared by playback, buses and scripting.
#[derive(Clone)]
pub struct AudioProcessors(
    #[cfg(feature = "test-support")] pub Arc<Shared>,
    #[cfg(not(feature = "test-support"))] Arc<Shared>,
);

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

pub trait AudioProcessorsInternal: Sized {
    fn is_same(&self, other: &Self) -> bool;
}

impl AudioProcessorsInternal for AudioProcessors {
    fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
