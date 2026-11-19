mod native;
mod parameters;
mod plugin;
pub use plugin::{AudioPlugin, AudioPluginId};
mod registry;
pub use registry::{AudioProcessor, AudioProcessorId, AudioProcessorKind, AudioProcessorRegistry};
mod shared;
pub use shared::AudioProcessors;
mod spatializer;
pub use spatializer::NativeSpatializerFactory;
#[cfg(all(target_arch = "wasm32", feature = "ffi"))]
pub(crate) mod web;

#[cfg(test)]
#[path = "../tests/processor/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/processor/fixture.rs"]
pub(crate) mod test_fixture;

use crate::{AudioError, DspEffect, DspEffectKind, DspParam, DspValue};
pub use acacia_audio_plugin_api as sdk;
use native::{Instance, Registration};
use std::sync::{Arc, atomic::Ordering};

struct DspDefinition {
    name: String,
    parameters: Box<[DspParam]>,
    native: Arc<Registration>,
    _storage: crate::memory::MemoryReservation,
}

/// An owned native DSP factory. Clones and live effects share its context lease.
#[derive(Clone)]
pub struct NativeDspFactory(Arc<DspDefinition>);

impl NativeDspFactory {
    /// Copy metadata and take ownership of the callback context on success only.
    ///
    /// # Safety
    /// Descriptor pointers must be valid while this call copies their data.
    /// Callbacks and context must obey the SDK's thread and lifetime contract,
    /// remain callable until release, and never unwind. Every non-null instance
    /// written by `create`, even on failure, must be safe to pass to `destroy`.
    pub unsafe fn from_descriptor(
        name: &str,
        descriptor: &sdk::FfiAudioDspDescriptor,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        // SAFETY: the caller passes a descriptor obeying the SDK contract, as
        // this function's contract states; no owner is needed.
        unsafe { Self::with_owner(name, descriptor, None, memory) }
    }

    /// # Safety
    /// As for `from_descriptor`. `owner` must keep the callbacks' code loaded.
    pub(super) unsafe fn with_owner(
        name: &str,
        descriptor: &sdk::FfiAudioDspDescriptor,
        owner: Option<Arc<dyn Send + Sync>>,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        validate_name(name)?;
        Registration::validate(&descriptor.processor)?;
        // SAFETY: the caller keeps the descriptor pointers valid for this call.
        let parameter_bytes = unsafe { parameters::storage_bytes(descriptor)? };
        let bytes =
            crate::memory::arc_storage_bytes::<DspDefinition>() + name.len() + parameter_bytes;
        let storage = memory.reserve(crate::AudioMemoryCategory::Dsp, bytes as u64)?;
        let registration = memory.reserve(
            crate::AudioMemoryCategory::Dsp,
            crate::memory::arc_storage_bytes::<Registration>() as u64,
        )?;
        // SAFETY: the caller keeps the descriptor pointers valid for this call.
        let parameters = unsafe { parameters::descriptors(descriptor)? };
        Ok(Self(Arc::new(DspDefinition {
            name: name.into(),
            parameters,
            native: Registration::new(descriptor.processor, owner, registration),
            _storage: storage,
        })))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn parameters(&self) -> &[DspParam] {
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

    pub(super) fn in_use(&self, owned_references: usize) -> bool {
        self.live_instances() != 0 || Arc::strong_count(&self.0) > owned_references
    }

    /// Allocate one processor and its bounded parameter storage off the render thread.
    pub fn create(
        &self,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        memory: &crate::AudioMemory,
    ) -> Result<Box<dyn DspEffect>, AudioError> {
        let bytes = size_of::<NativeDsp>() + parameters::value_storage_bytes(&self.0.parameters);
        let storage = memory.reserve(crate::AudioMemoryCategory::Dsp, bytes as u64)?;
        let mut instance =
            Instance::create(self.0.native.clone(), max_frames, channels, sample_rate)?;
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
        Ok(Box::new(NativeDsp {
            definition: self.0.clone(),
            instance,
            values,
            _storage: storage,
        }))
    }
}

struct NativeDsp {
    definition: Arc<DspDefinition>,
    instance: Instance,
    values: Vec<DspValue<'static>>,
    _storage: crate::memory::MemoryReservation,
}

impl DspEffect for NativeDsp {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        _sidechain: Option<crate::dsp::DspSidechain<'_>>,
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
        self.instance
            .frames(self.instance.registration.callbacks.tail_frames)
    }
    fn latency_frames(&self) -> usize {
        self.instance
            .frames(self.instance.registration.callbacks.latency_frames)
    }
    fn set_param(&mut self, index: usize, value: DspValue<'_>) -> bool {
        let Some(parameter) = self.definition.parameters.get(index) else {
            return false;
        };
        let Ok(value) = parameter.clamp(value) else {
            return false;
        };
        if !self.instance.set_param(index, &parameters::to_ffi(&value)) {
            return false;
        }
        parameters::copy_value(&mut self.values[index], value);
        true
    }
    fn param(&self, index: usize) -> Option<DspValue<'_>> {
        self.values.get(index).map(DspValue::borrowed)
    }
    fn params(&self) -> &[DspParam] {
        &self.definition.parameters
    }
    fn name(&self) -> &str {
        &self.definition.name
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Custom
    }
}

pub(crate) fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.trim().is_empty() || name.len() > 256 || name.contains('\0') {
        Err(invalid(
            "processor name must contain 1..256 bytes without NUL",
        ))
    } else {
        Ok(())
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "native audio processor",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/processor/storage.rs"]
mod storage_tests;
