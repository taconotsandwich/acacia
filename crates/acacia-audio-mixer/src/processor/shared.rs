use super::registry::AudioProcessorRegistry;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{Arc, Mutex, MutexGuard};
test_access! {

struct Shared<H: ControlHost> {
#[cfg(feature="test-support")]
    pub registry: Mutex<AudioProcessorRegistry<H>>,
#[cfg(not(feature="test-support"))]
    registry: Mutex<AudioProcessorRegistry<H>>,
    _storage: MemoryReservation,
}
}

/// The runtime's processor registrations, shared by playback, buses and scripting.
#[derive(Clone)]
pub struct AudioProcessors<H: ControlHost>(
    #[cfg(feature = "test-support")] pub Arc<Shared<H>>,
    #[cfg(not(feature = "test-support"))] Arc<Shared<H>>,
);

impl<H: ControlHost> acacia_ecs::Resource for AudioProcessors<H> {}

impl<H: ControlHost> AudioProcessors<H> {
    pub fn new(memory: &AudioMemory) -> Result<Self, AudioError> {
        let storage = memory.reserve(
            AudioMemoryCategory::Dsp,
            arc_storage_bytes::<Shared<H>>() as u64,
        )?;
        Ok(Self(Arc::new(Shared {
            registry: Mutex::new(AudioProcessorRegistry::default()),
            _storage: storage,
        })))
    }

    /// The registry in `slot`, prepared on first use.
    pub fn get_or_prepare<'a>(
        slot: &'a std::sync::OnceLock<Self>,
        memory: &AudioMemory,
    ) -> Result<&'a Self, AudioError> {
        if slot.get().is_none() {
            // Prepare before publishing. Concurrent callers may prepare a second
            // owner, which is released if another caller initialized first.
            let _ = slot.set(Self::new(memory)?);
        }
        Ok(slot.get().expect("processor registry initialized"))
    }

    pub fn dsp(
        &self,
        name: &str,
    ) -> Result<acacia_audio_dsp::processor::NativeDspFactory, AudioError> {
        let registry = self.lock();
        let id = registry.find(name).ok_or_else(|| {
            acacia_audio_dsp::processor::invalid("unknown or unregistered processor")
        })?;
        registry.get(id)?.dsp().cloned()
    }

    /// Hold this guard only on the control thread, outside processor callbacks.
    pub fn lock(&self) -> MutexGuard<'_, AudioProcessorRegistry<H>> {
        self.0.registry.lock().expect("audio processor registry")
    }
}

pub trait AudioProcessorsInternal: Sized {
    fn is_same(&self, other: &Self) -> bool;
}

impl<H: ControlHost> AudioProcessorsInternal for AudioProcessors<H> {
    fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<H: ControlHost> acacia_audio_source_graph::DspLookup for AudioProcessors<H> {
    fn dsp(&self, name: &str) -> Result<acacia_audio_dsp::processor::NativeDspFactory, AudioError> {
        self.dsp(name)
    }
}
