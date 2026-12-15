use super::AudioPlugin;
use super::AudioPluginId;
use acacia_audio_clock::ports::ControlHost;
use acacia_audio_clock::ports::{SpatializerHost, SpatializerInsertion};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::vector::DspVec;
use acacia_audio_dsp::processor::NativeEffectFactory;
use acacia_audio_dsp::processor::NativeSpatializerFactory;
use acacia_audio_dsp::processor::invalid;
use acacia_audio_effects::validate_processor_name;
use acacia_audio_plugin_api as sdk;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct AudioProcessorId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioProcessorKind {
    Effect,
    Spatializer,
}

#[derive(Clone)]
pub enum AudioProcessor {
    Effect(NativeEffectFactory),
    Spatializer(NativeSpatializerFactory),
}

impl AudioProcessor {
    pub fn kind(&self) -> AudioProcessorKind {
        match self {
            Self::Effect(_) => AudioProcessorKind::Effect,
            Self::Spatializer(_) => AudioProcessorKind::Spatializer,
        }
    }
    pub fn name(&self) -> &str {
        match self {
            Self::Effect(factory) => factory.name(),
            Self::Spatializer(factory) => factory.name(),
        }
    }
    pub fn fault_count(&self) -> u64 {
        match self {
            Self::Effect(factory) => factory.fault_count(),
            Self::Spatializer(factory) => factory.fault_count(),
        }
    }
    pub fn live_instances(&self) -> usize {
        match self {
            Self::Effect(factory) => factory.live_instances(),
            Self::Spatializer(factory) => factory.live_instances(),
        }
    }
    pub fn effect(&self) -> Result<&NativeEffectFactory, AudioError> {
        match self {
            Self::Effect(factory) => Ok(factory),
            Self::Spatializer(_) => Err(invalid("processor is not an effect factory")),
        }
    }
}

#[derive(Default)]
pub struct AudioProcessorRegistry<H: ControlHost> {
    host: std::marker::PhantomData<fn() -> H>,
    pub(super) entries: DspVec<(AudioProcessorId, AudioProcessor)>,
    pub(super) plugins: DspVec<(AudioPluginId, AudioPlugin)>,
}

impl<H: ControlHost> AudioProcessorRegistry<H> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (AudioProcessorId, &AudioProcessor)> {
        self.entries.iter().map(|(id, processor)| (*id, processor))
    }
    pub fn get(&self, id: AudioProcessorId) -> Result<&AudioProcessor, AudioError> {
        self.entries
            .iter()
            .find(|(current, _)| *current == id)
            .map(|(_, processor)| processor)
            .ok_or_else(|| invalid("unknown or unregistered processor"))
    }
    pub fn find(&self, name: &str) -> Option<AudioProcessorId> {
        self.iter()
            .find_map(|(id, processor)| (processor.name() == name).then_some(id))
    }

    /// Own the callback context on success only. Metadata is copied immediately.
    ///
    /// # Safety
    /// The descriptor must satisfy `NativeEffectFactory::from_descriptor`'s contract.
    pub unsafe fn register_effect(
        &mut self,
        name: &str,
        descriptor: &sdk::FfiAudioEffectDescriptor,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<AudioProcessorId, AudioError> {
        let id = self.reserve_id(name)?;
        let index = self.entries.len();
        let insertion = self.entries.prepare_insert(index, 1, memory)?;
        // SAFETY: the caller upholds `NativeEffectFactory::from_descriptor`'s contract.
        let factory = unsafe { NativeEffectFactory::from_descriptor(name, descriptor, memory)? };
        insertion.commit(std::iter::once((id, AudioProcessor::Effect(factory))));
        Ok(id)
    }

    /// Register a factory selectable by name when playing spatial voices.
    ///
    /// # Safety
    /// The descriptor must satisfy `NativeSpatializerFactory::from_descriptor`'s
    /// contract. Rejection retains no context and invokes no release callback.
    pub unsafe fn register_spatializer(
        &mut self,
        audio: &mut H::State,
        name: &str,
        descriptor: &sdk::FfiAudioSpatializerDescriptor,
    ) -> Result<AudioProcessorId, AudioError>
    where
        H::State: SpatializerHost<AudioProcessorId, AudioProcessor>,
    {
        audio.validate_native_spatializer_name(name)?;
        let id = self.reserve_id(name)?;
        let memory = audio.memory();
        let index = self.entries.len();
        let insertion = self.entries.prepare_insert(index, 1, &memory)?;
        let spatializers = audio.prepare_native_spatializers(1)?;
        // SAFETY: the caller upholds the factory constructor's contract.
        let factory = unsafe { NativeSpatializerFactory::from_descriptor(name, descriptor, &memory)? };
        let entries = [(id, AudioProcessor::Spatializer(factory))];
        spatializers.commit(&entries);
        insertion.commit(entries.into_iter());
        Ok(id)
    }

    /// Remove the registration for future uses and return its owned lease.
    /// Existing instances retain their own leases until render reclamation.
    pub fn unregister(&mut self, audio: &mut H::State, id: AudioProcessorId) -> Result<AudioProcessor, AudioError>
    where
        H::State: SpatializerHost<AudioProcessorId, AudioProcessor>,
    {
        let index = self
            .entries
            .iter()
            .position(|(current, _)| *current == id)
            .ok_or_else(|| invalid("unknown or unregistered processor"))?;
        let processor = self.entries.remove(index).1;
        if let AudioProcessor::Spatializer(factory) = &processor {
            audio.remove_native_spatializer(id, factory.name());
        }
        Ok(processor)
    }

    pub(super) fn reserve_id(&self, name: &str) -> Result<AudioProcessorId, AudioError> {
        validate_processor_name(name)?;
        if self.find(name).is_some() {
            return Err(invalid("processor name is already registered"));
        }
        // Never reuse ids across registries/worlds: stale managed handles must
        // not address a registration created after a runtime or world restart.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map(AudioProcessorId)
            .map_err(|_| invalid("processor id space exhausted"))
    }
}
