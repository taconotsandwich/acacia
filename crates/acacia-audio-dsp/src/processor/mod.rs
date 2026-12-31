use acacia_audio_core::memory::AudioMemoryInternal;
mod native;
mod parameters;
pub(crate) mod spatializer;
pub use spatializer::NativeSpatializerFactory;

#[cfg(test)]
#[path = "../tests/processor/mod.rs"]
mod tests;

use acacia_audio_core::AudioError;
use acacia_audio_effects::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectParameterValue, AudioEffectProcessor, AudioEffectSidechain,
    validate_processor_name,
};

use native::{Instance, Registration};
use std::sync::{Arc, atomic::Ordering};

struct EffectDefinition {
    name: String,
    parameters: Box<[AudioEffectParameterInfo]>,
    native: Arc<Registration>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

/// An owned native audio effect factory. Clones and live effects share its context lease.
#[derive(Clone)]
pub struct NativeEffectFactory(Arc<EffectDefinition>);

impl NativeEffectFactory {
    /// Copy metadata and take ownership of the callback context on success only.
    ///
    /// # Safety
    /// Descriptor pointers must be valid while this call copies their data.
    /// Callbacks and context must obey the SDK's thread and lifetime contract,
    /// remain callable until release, and never unwind. Every non-null instance
    /// written by `create`, even on failure, must be safe to pass to `destroy`.
    pub unsafe fn from_descriptor(
        name: &str,
        descriptor: &acacia_audio_plugin_api::FfiAudioEffectDescriptor,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        // SAFETY: the caller passes a descriptor obeying the SDK contract, as
        // this function's contract states; no owner is needed.
        unsafe { Self::with_owner(name, descriptor, None, memory) }
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn parameters(&self) -> &[AudioEffectParameterInfo] {
        &self.0.parameters
    }
    /// Failed creations plus transitions into a faulted state. A faulted
    /// processor stays silent until reset succeeds; repeated blocks count once.
    pub fn fault_count(&self) -> u64 {
        self.0.native.failures.load(Ordering::Relaxed)
    }
    pub fn live_instances(&self) -> usize {
        self.0.native.instances.load(Ordering::Relaxed)
    }

    /// Allocate one processor and its bounded parameter storage off the render thread.
    pub fn create(
        &self,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<dyn AudioEffectProcessor>, AudioError> {
        let bytes = size_of::<NativeEffect>() + parameters::value_storage_bytes(&self.0.parameters);
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?;
        let mut instance = Instance::create(self.0.native.clone(), max_frames, channels, sample_rate)?;
        let values = parameters::initial_values(&self.0.parameters);
        for (index, value) in values.iter().enumerate() {
            if !instance.set_param(index, &parameters::to_ffi(value)) {
                return Err(invalid("processor rejected its default parameter"));
            }
        }
        instance.frames(instance.registration.callbacks.latency_frames);
        instance.frames(instance.registration.callbacks.tail_frames);
        if instance.faulted.get() {
            return Err(invalid("processor frame query failed"));
        }
        Ok(Box::new(NativeEffect {
            definition: self.0.clone(),
            instance,
            values,
            _storage: storage,
        }))
    }
}

struct NativeEffect {
    definition: Arc<EffectDefinition>,
    instance: Instance,
    values: Vec<AudioEffectParameterValue<'static>>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl AudioEffectProcessor for NativeEffect {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        _sidechain: Option<AudioEffectSidechain<'_>>,
    ) {
        self.instance.process(buffer, frames, channels, sample_rate);
    }
    fn reset(&mut self) {
        self.instance.reset();
        // Some foreign resets restore defaults. Reapply the host's accepted
        // values so they survive resets just like built-in effect parameters.
        for (index, value) in self.values.iter().enumerate() {
            if !self.instance.set_param(index, &parameters::to_ffi(value)) {
                break;
            }
        }
    }
    fn tail_samples(&self) -> usize {
        self.instance.frames(self.instance.registration.callbacks.tail_frames)
    }
    fn latency_frames(&self) -> usize {
        self.instance
            .frames(self.instance.registration.callbacks.latency_frames)
    }
    fn set_param(&mut self, index: usize, value: AudioEffectParameterValue<'_>) -> bool {
        let Some(parameter) = self.definition.parameters.get(index) else {
            return false;
        };
        let Ok(value) = acacia_audio_effects::engine::clamp_value(parameter, value) else {
            return false;
        };
        if !self.instance.set_param(index, &parameters::to_ffi(&value)) {
            return false;
        }
        parameters::copy_value(&mut self.values[index], value);
        true
    }
    fn param(&self, index: usize) -> Option<AudioEffectParameterValue<'_>> {
        self.values.get(index).map(acacia_audio_effects::engine::borrowed_value)
    }
    fn params(&self) -> &[AudioEffectParameterInfo] {
        &self.definition.parameters
    }
    fn name(&self) -> &str {
        &self.definition.name
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
}

pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "native audio processor",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/processor/storage.rs"]
mod storage_tests;

pub trait NativeEffectFactoryInternal: Sized {
    /// # Safety
    /// As for `from_descriptor`. `owner` must keep the callbacks' code loaded.
    unsafe fn with_owner(
        name: &str,
        descriptor: &acacia_audio_plugin_api::FfiAudioEffectDescriptor,
        owner: Option<Arc<dyn Send + Sync>>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError>;

    fn in_use(&self, owned_references: usize) -> bool;
}

impl NativeEffectFactoryInternal for NativeEffectFactory {
    /// # Safety
    /// As for `from_descriptor`. `owner` must keep the callbacks' code loaded.
    unsafe fn with_owner(
        name: &str,
        descriptor: &acacia_audio_plugin_api::FfiAudioEffectDescriptor,
        owner: Option<Arc<dyn Send + Sync>>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        validate_processor_name(name)?;
        Registration::validate(&descriptor.processor)?;
        // SAFETY: the caller keeps the descriptor pointers valid for this call.
        let parameter_bytes = unsafe { parameters::storage_bytes(descriptor)? };
        let bytes = acacia_audio_core::memory::arc_storage_bytes::<EffectDefinition>() + name.len() + parameter_bytes;
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?;
        let registration = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Registration>() as u64,
        )?;
        // SAFETY: the caller keeps the descriptor pointers valid for this call.
        let parameters = unsafe { parameters::descriptors(descriptor)? };
        Ok(Self(Arc::new(EffectDefinition {
            name: name.into(),
            parameters,
            native: Registration::new(descriptor.processor, owner, registration),
            _storage: storage,
        })))
    }

    fn in_use(&self, owned_references: usize) -> bool {
        self.live_instances() != 0 || Arc::strong_count(&self.0) > owned_references
    }
}
