use super::{invalid, native::Instance, native::Registration};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_effects::validate_processor_name;
use acacia_audio_plugin_api as sdk;
use acacia_audio_spatial::spatial::hrtf::HrtfSpatializer;
use std::sync::{Arc, atomic::Ordering};

struct Definition {
    name: String,
    native: Arc<Registration>,
    set_direction: sdk::FfiAudioSpatializerDirection,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

#[derive(Clone)]
pub struct NativeSpatializerFactory(Arc<Definition>);

impl NativeSpatializerFactory {
    /// Copy the descriptor and take context ownership on success only.
    ///
    /// # Safety
    /// Callbacks and context must obey the SDK contract, remain callable while
    /// any factory or instance exists, and never unwind. Every non-null instance
    /// returned by `create`, including on failure, must be destroyable.
    pub unsafe fn from_descriptor(
        name: &str,
        descriptor: &sdk::FfiAudioSpatializerDescriptor,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        // SAFETY: the caller passes a descriptor obeying the SDK contract, as
        // this function's contract states; no owner is needed.
        unsafe { Self::with_owner(name, descriptor, None, memory) }
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn fault_count(&self) -> u64 {
        self.0.native.failures.load(Ordering::Relaxed)
    }
    pub fn live_instances(&self) -> usize {
        self.0.native.instances.load(Ordering::Relaxed)
    }

    /// Prepare a renderer for the current per-frame stereo spatialization path.
    pub fn create(
        &self,
        sample_rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<dyn HrtfSpatializer>, AudioError> {
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            size_of::<NativeSpatializer>() as u64,
        )?;
        let instance = Instance::create(self.0.native.clone(), 1, 2, sample_rate)?;
        let latency = instance.frames(instance.registration.callbacks.latency_frames);
        instance.frames(instance.registration.callbacks.tail_frames);
        let mut renderer = NativeSpatializer {
            definition: self.0.clone(),
            instance,
            direction: [0.0; 2],
            latency,
            _storage: storage,
        };
        renderer.set_direction(0.0, 0.0);
        if renderer.instance.faulted.get() {
            return Err(invalid("spatializer initialization callback failed"));
        }
        Ok(Box::new(renderer))
    }
}

struct NativeSpatializer {
    definition: Arc<Definition>,
    instance: Instance,
    direction: [f32; 2],
    latency: usize,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl HrtfSpatializer for NativeSpatializer {
    fn set_direction(&mut self, azimuth: f32, elevation: f32) {
        if self.instance.faulted.get() {
            return;
        }
        if !azimuth.is_finite() || !elevation.is_finite() {
            self.instance.fail();
            return;
        }
        // SAFETY: `set_direction` was checked non-null at registration and
        // `state` is a live instance, accessed serially.
        let success = unsafe {
            self.definition.set_direction.unwrap()(self.instance.state.as_ptr(), azimuth, elevation)
        };
        if success == 1
            && self
                .instance
                .frames(self.instance.registration.callbacks.latency_frames)
                == self.latency
        {
            self.direction = [azimuth, elevation];
        } else {
            self.instance.fail();
        }
    }
    fn process(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        self.instance
            .process(&mut input, 1, 2, self.instance.format.sample_rate);
        input
    }
    fn reset(&mut self) {
        self.instance.reset();
        self.set_direction(self.direction[0], self.direction[1]);
    }
    fn tail_frames(&self) -> usize {
        self.instance
            .frames(self.instance.registration.callbacks.tail_frames)
    }
    fn latency_frames(&self) -> usize {
        if self.instance.faulted.get() {
            0
        } else {
            self.latency
        }
    }
}

pub trait NativeSpatializerFactoryInternal: Sized {
    /// # Safety
    /// As for `from_descriptor`. `owner` must keep the callbacks' code loaded.
    unsafe fn with_owner(
        name: &str,
        descriptor: &sdk::FfiAudioSpatializerDescriptor,
        owner: Option<Arc<dyn Send + Sync>>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError>;

    fn in_use(&self, owned_references: usize) -> bool;
}

impl NativeSpatializerFactoryInternal for NativeSpatializerFactory {
    /// # Safety
    /// As for `from_descriptor`. `owner` must keep the callbacks' code loaded.
    unsafe fn with_owner(
        name: &str,
        descriptor: &sdk::FfiAudioSpatializerDescriptor,
        owner: Option<Arc<dyn Send + Sync>>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        validate_processor_name(name)?;
        Registration::validate(&descriptor.processor)?;
        if descriptor.set_direction.is_none() {
            return Err(invalid("spatializer direction callback is required"));
        }
        if descriptor.processor.set_param.is_some() {
            return Err(invalid(
                "spatializers use direction controls, not DSP parameters",
            ));
        }
        let bytes = acacia_audio_core::memory::arc_storage_bytes::<Definition>() + name.len();
        let storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?;
        let registration = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Registration>() as u64,
        )?;
        Ok(Self(Arc::new(Definition {
            name: name.into(),
            native: Registration::new(descriptor.processor, owner, registration),
            set_direction: descriptor.set_direction,
            _storage: storage,
        })))
    }

    fn in_use(&self, owned_references: usize) -> bool {
        self.live_instances() != 0 || Arc::strong_count(&self.0) > owned_references
    }
}
