use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};
use acacia_audio_dsp::processor::invalid;
use acacia_audio_plugin_api as sdk;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/processor/web.js")]
unsafe extern "C" {
    fn context_bytes() -> u32;
    fn context_copy(descriptor: u32, direction: u32, capacity: u32, role: u32) -> u32;
    fn context_free(context: u32, accepted: bool) -> bool;
    fn instance_bytes(frames: u32, channels: u32, capacity: u32) -> u32;
    fn create(context: u32, frames: u32, channels: u32, rate: u32) -> u32;
    fn destroy(instance: u32) -> bool;
    fn process(instance: u32, samples: usize, frames: u32) -> u8;
    fn reset(instance: u32) -> u8;
    fn frames(instance: u32, tail: bool, output: usize) -> u8;
    fn parameter(instance: u32, index: u32, value: usize) -> u8;
    fn direction(instance: u32, azimuth: f32, elevation: f32) -> u8;
}

pub(crate) struct Context {
    managed: u32,
    capacity: u32,
    accepted: bool,
    memory: AudioMemory,
    reservation: Option<MemoryReservation>,
}

impl Context {
    test_access! {
        pub(crate) fn new(
            descriptor: u32,
            direction: u32,
            capacity: u32,
            role: u32,
            memory: AudioMemory,
        ) -> Result<Box<Self>, AudioError> {
            let reservation = memory.reserve(
                AudioMemoryCategory::Dsp,
                size_of::<Self>() as u64 + u64::from(context_bytes()),
            )?;
            let managed = context_copy(descriptor, direction, capacity, role);
            if managed == 0 {
                return Err(invalid("managed processor descriptor or allocation failed"));
            }
            Ok(Box::new(Self {
                managed,
                capacity,
                accepted: false,
                memory,
                reservation: Some(reservation),
            }))
        }
    }

    pub(crate) fn descriptor(&mut self, dsp: bool) -> sdk::FfiAudioProcessorDescriptor {
        sdk::FfiAudioProcessorDescriptor {
            context: (self as *mut Self).cast(),
            create: Some(create_instance),
            destroy: Some(destroy_instance),
            process: Some(process_instance),
            reset: Some(reset_instance),
            latency_frames: Some(latency_frames),
            tail_frames: Some(tail_frames),
            set_param: dsp.then_some(set_parameter),
            release_context: Some(release_context),
            ..Default::default()
        }
    }

    pub(crate) fn accept(mut self: Box<Self>) {
        self.accepted = true;
        // The native registry now owns this stable allocation through its SDK
        // release callback. Rejection instead drops the still-unaccepted box.
        let _ = Box::into_raw(self);
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if !context_free(self.managed, self.accepted) {
            // A failed foreign destructor does not prove its allocation ended.
            // Keep its admitted bytes charged rather than claiming reclamation.
            std::mem::forget(self.reservation.take());
        }
    }
}

struct WebInstance {
    managed: u32,
    reservation: Option<MemoryReservation>,
}

impl Drop for WebInstance {
    fn drop(&mut self) {
        if !destroy(self.managed) {
            std::mem::forget(self.reservation.take());
        }
    }
}

unsafe extern "C" fn create_instance(
    context: *mut u8,
    format: *const sdk::FfiAudioProcessorFormat,
    output: *mut *mut u8,
) -> u8 {
    // SAFETY: native Instance::create passes the live context this
    // registration owns and retains the registration for the call.
    // Allocation and preparation occur off the render thread.
    let context = unsafe { &*context.cast::<Context>() };
    // SAFETY: native Instance::create passes a valid format for the call.
    let format = unsafe { &*format };
    let bytes = instance_bytes(format.max_frames, format.channels, context.capacity);
    if bytes == 0 {
        return 0;
    }
    let Ok(reservation) = context.memory.reserve(
        AudioMemoryCategory::Dsp,
        size_of::<WebInstance>() as u64 + u64::from(bytes),
    ) else {
        return 0;
    };
    let managed = create(
        context.managed,
        format.max_frames,
        format.channels,
        format.sample_rate,
    );
    if managed == 0 {
        return 0;
    }
    let instance = Box::new(WebInstance {
        managed,
        reservation: Some(reservation),
    });
    // SAFETY: native Instance::create passes a writable instance slot.
    unsafe { output.write(Box::into_raw(instance).cast()) };
    1
}

unsafe extern "C" fn release_context(context: *mut u8) {
    // SAFETY: the SDK registry releases the context box that accept leaked,
    // once, after the last factory and instance.
    drop(unsafe { Box::from_raw(context.cast::<Context>()) });
}

unsafe extern "C" fn destroy_instance(instance: *mut u8) {
    // SAFETY: the native wrapper destroys each box create_instance returned
    // exactly once.
    drop(unsafe { Box::from_raw(instance.cast::<WebInstance>()) });
}

unsafe fn token(instance: *mut u8) -> u32 {
    // SAFETY: every callback receives the live box returned by
    // create_instance; the native wrapper serializes access and reclaims it
    // off the render thread.
    unsafe { (*instance.cast::<WebInstance>()).managed }
}

unsafe extern "C" fn process_instance(instance: *mut u8, samples: *mut f32, count: u32) -> u8 {
    // SAFETY: the native wrapper passes create_instance's live box.
    process(unsafe { token(instance) }, samples as usize, count)
}

unsafe extern "C" fn reset_instance(instance: *mut u8) -> u8 {
    // SAFETY: the native wrapper passes create_instance's live box.
    reset(unsafe { token(instance) })
}

unsafe extern "C" fn latency_frames(instance: *mut u8, output: *mut u64) -> u8 {
    // SAFETY: the native wrapper passes create_instance's live box.
    frames(unsafe { token(instance) }, false, output as usize)
}

unsafe extern "C" fn tail_frames(instance: *mut u8, output: *mut u64) -> u8 {
    // SAFETY: the native wrapper passes create_instance's live box.
    frames(unsafe { token(instance) }, true, output as usize)
}

unsafe extern "C" fn set_parameter(
    instance: *mut u8,
    index: u32,
    value: *const sdk::FfiAudioProcessorValue,
) -> u8 {
    // SAFETY: the native wrapper passes create_instance's live box.
    parameter(unsafe { token(instance) }, index, value as usize)
}

pub(crate) unsafe extern "C" fn set_direction(
    instance: *mut u8,
    azimuth: f32,
    elevation: f32,
) -> u8 {
    // SAFETY: the native wrapper passes create_instance's live box.
    direction(unsafe { token(instance) }, azimuth, elevation)
}
