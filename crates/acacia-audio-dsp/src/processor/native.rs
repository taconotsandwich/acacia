use super::invalid;
use acacia_audio_core::AudioError;
use acacia_audio_plugin_api as sdk;
use std::{
    cell::Cell,
    ptr::NonNull,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

pub(super) struct Registration {
    pub callbacks: sdk::FfiAudioProcessorDescriptor,
    pub failures: AtomicU64,
    pub instances: AtomicUsize,
    // Dropped after release_context, keeping foreign code callable through the
    // final instance destructor and registration cleanup.
    _owner: Option<Arc<dyn Send + Sync>>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

// SAFETY: the unsafe factory constructor requires a transferable context and
// callbacks that can create independent instances concurrently. No borrowed descriptor
// memory is retained, and instances themselves are never accessed concurrently.
unsafe impl Send for Registration {}
// SAFETY: as for `Send`, the registration only exposes immutable callbacks and
// atomics, and its context supports concurrent creation by contract.
unsafe impl Sync for Registration {}

impl Registration {
    pub fn validate(callbacks: &sdk::FfiAudioProcessorDescriptor) -> Result<(), AudioError> {
        if callbacks.abi_version != sdk::AUDIO_PROCESSOR_ABI_VERSION
            || callbacks.struct_size as usize
                != std::mem::size_of::<sdk::FfiAudioProcessorDescriptor>()
        {
            return Err(invalid("processor ABI version or descriptor size mismatch"));
        }
        if callbacks.create.is_none()
            || callbacks.destroy.is_none()
            || callbacks.process.is_none()
            || callbacks.reset.is_none()
        {
            return Err(invalid(
                "create, destroy, process and reset callbacks are required",
            ));
        }
        Ok(())
    }

    pub fn new(
        callbacks: sdk::FfiAudioProcessorDescriptor,
        owner: Option<Arc<dyn Send + Sync>>,
        storage: acacia_audio_core::memory::MemoryReservation,
    ) -> Arc<Self> {
        Arc::new(Self {
            callbacks,
            failures: AtomicU64::new(0),
            instances: AtomicUsize::new(0),
            _owner: owner,
            _storage: storage,
        })
    }

    pub fn failure(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(release) = self.callbacks.release_context {
            // SAFETY: the last lease on the registration drops after its final
            // instance was destroyed, so the context is released exactly once.
            unsafe { release(self.callbacks.context) };
        }
    }
}

pub(super) struct Instance {
    pub registration: Arc<Registration>,
    pub state: NonNull<u8>,
    pub format: sdk::FfiAudioProcessorFormat,
    pub faulted: Cell<bool>,
}

// SAFETY: a native instance may move to the render thread after construction.
// The callback contract requires this; access is serial through its DspEffect.
unsafe impl Send for Instance {}

impl Instance {
    pub fn create(
        registration: Arc<Registration>,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
    ) -> Result<Self, AudioError> {
        let format = sdk::FfiAudioProcessorFormat {
            max_frames: u32::try_from(max_frames).map_err(|_| invalid("invalid block size"))?,
            channels: u32::try_from(channels).map_err(|_| invalid("invalid channel count"))?,
            sample_rate,
        };
        if max_frames == 0
            || channels == 0
            || sample_rate == 0
            || max_frames
                .checked_mul(channels)
                .is_none_or(|samples| samples > isize::MAX as usize / 4)
        {
            return Err(invalid("invalid processor format"));
        }
        let mut state = std::ptr::null_mut();
        // SAFETY: `create` was checked non-null at registration and receives the
        // registration context, a live format and a writable instance slot.
        let created = unsafe {
            registration.callbacks.create.unwrap()(
                registration.callbacks.context,
                &format,
                &mut state,
            )
        };
        let Some(state) = NonNull::new(state) else {
            registration.failure();
            return Err(invalid(
                "processor creation failed or returned a null instance",
            ));
        };
        registration.instances.fetch_add(1, Ordering::Relaxed);
        let instance = Self {
            registration,
            state,
            format,
            faulted: Cell::new(false),
        };
        if created != 1 {
            instance.registration.failure();
            return Err(invalid("processor creation failed"));
        }
        Ok(instance)
    }

    pub fn fail(&self) {
        if !self.faulted.replace(true) {
            self.registration.failure();
        }
    }

    pub fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
    ) {
        let valid = channels == self.format.channels as usize
            && sample_rate == self.format.sample_rate
            && frames <= self.format.max_frames as usize
            && frames
                .checked_mul(channels)
                .is_some_and(|samples| samples <= buffer.len());
        if !valid {
            self.fail();
        }
        if self.faulted.get() {
            buffer.fill(0.0);
            return;
        }
        let samples = &mut buffer[..frames * channels];
        if frames == 0 {
            return;
        }
        // SAFETY: `state` is a live instance and `samples` holds `frames *
        // channels` writable samples for this call, as the SDK requires.
        let success = unsafe {
            self.registration.callbacks.process.unwrap()(
                self.state.as_ptr(),
                samples.as_mut_ptr(),
                frames as u32,
            )
        };
        if success != 1 {
            self.fail();
            samples.fill(0.0);
        } else {
            for sample in samples {
                if !sample.is_finite() {
                    *sample = 0.0;
                }
            }
        }
    }

    pub fn reset(&mut self) {
        // SAFETY: `reset` was checked non-null and `state` is a live instance.
        let success = unsafe { self.registration.callbacks.reset.unwrap()(self.state.as_ptr()) };
        if success == 1 {
            self.faulted.set(false);
        } else {
            self.fail();
        }
    }

    pub fn frames(&self, query: sdk::FfiAudioProcessorFrames) -> usize {
        if self.faulted.get() {
            return 0;
        }
        let Some(query) = query else {
            return 0;
        };
        let mut frames = 0;
        // SAFETY: `state` is a live instance and `frames` a writable slot.
        if unsafe { query(self.state.as_ptr(), &mut frames) } != 1 {
            self.fail();
            return 0;
        }
        frames.min(usize::MAX as u64) as usize
    }

    pub fn set_param(&mut self, index: usize, value: &sdk::FfiAudioProcessorValue) -> bool {
        let Some(set) = self.registration.callbacks.set_param else {
            return false;
        };
        if self.faulted.get() {
            return false;
        }
        // SAFETY: `state` is a live instance and `value` and its data stay
        // borrowed for the duration of the call.
        if unsafe { set(self.state.as_ptr(), index as u32, value) } != 1 {
            self.fail();
            return false;
        }
        true
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: `destroy` was checked non-null and `state` is the live
        // instance written by `create`, destroyed exactly once.
        unsafe { self.registration.callbacks.destroy.unwrap()(self.state.as_ptr()) };
        self.registration.instances.fetch_sub(1, Ordering::Relaxed);
    }
}
