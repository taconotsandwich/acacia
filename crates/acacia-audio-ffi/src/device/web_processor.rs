use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};
use acacia_audio_dsp::processor::invalid;
use acacia_audio_plugin_api as sdk;
use acacia_scripting_core::abi::HandleTable;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/device/web_processor.js")]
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

/// Maps opaque C plugin `*mut u8` tokens to generational `HandleTable` ids so
/// 32-bit wasm32 pointers never dereference raw allocations or suffer UB on
/// double release.
struct PtrHandleTable<T> {
    table: HandleTable<T>,
    tokens: BTreeMap<usize, u64>,
    next_token: usize,
}

impl<T> PtrHandleTable<T> {
    const fn new() -> Self {
        Self {
            table: HandleTable::new(),
            tokens: BTreeMap::new(),
            next_token: 1,
        }
    }

    fn insert(&mut self, value: T) -> Option<*mut u8> {
        let id = self.table.insert(value)?;
        let mut token = self.next_token;
        while token == 0 || self.tokens.contains_key(&token) {
            token = token.wrapping_add(1);
        }
        self.next_token = token.wrapping_add(1);
        self.tokens.insert(token, id);
        Some(core::ptr::without_provenance_mut(token))
    }

    fn get(&self, ptr: *mut u8) -> Option<&T> {
        let id = *self.tokens.get(&(ptr as usize))?;
        self.table.get(id)
    }

    fn get_mut(&mut self, ptr: *mut u8) -> Option<&mut T> {
        let id = *self.tokens.get(&(ptr as usize))?;
        self.table.get_mut(id)
    }

    fn remove(&mut self, ptr: *mut u8) -> Option<T> {
        let id = self.tokens.remove(&(ptr as usize))?;
        self.table.remove(id)
    }
}

static CONTEXTS: Mutex<PtrHandleTable<Context>> = Mutex::new(PtrHandleTable::new());
static INSTANCES: Mutex<PtrHandleTable<WebInstance>> = Mutex::new(PtrHandleTable::new());

pub(crate) struct Context {
    managed: u32,
    capacity: u32,
    accepted: bool,
    memory: AudioMemory,
    reservation: Option<MemoryReservation>,
}

pub(crate) struct PendingContext {
    token: *mut u8,
    accepted: bool,
}

impl PendingContext {
    pub(crate) fn new(
        descriptor: u32,
        direction: u32,
        capacity: u32,
        role: u32,
        memory: AudioMemory,
    ) -> Result<Self, AudioError> {
        let reservation = memory.reserve(
            AudioMemoryCategory::Dsp,
            size_of::<Context>() as u64 + u64::from(context_bytes()),
        )?;
        let managed = context_copy(descriptor, direction, capacity, role);
        if managed == 0 {
            return Err(invalid("managed processor descriptor or allocation failed"));
        }
        let ctx = Context {
            managed,
            capacity,
            accepted: false,
            memory,
            reservation: Some(reservation),
        };
        let Some(token) = CONTEXTS.lock().unwrap_or_else(PoisonError::into_inner).insert(ctx) else {
            return Err(invalid("web audio processor handle table is full"));
        };
        Ok(Self { token, accepted: false })
    }

    pub(crate) fn descriptor(&self, dsp: bool) -> sdk::FfiAudioProcessorDescriptor {
        sdk::FfiAudioProcessorDescriptor {
            context: self.token,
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

    pub(crate) fn accept(mut self) {
        if let Some(ctx) = CONTEXTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(self.token)
        {
            ctx.accepted = true;
        }
        self.accepted = true;
    }
}

impl Drop for PendingContext {
    fn drop(&mut self) {
        if !self.accepted {
            let _ = CONTEXTS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(self.token);
        }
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
    acacia_scripting_core::abi::guard(|| {
        let Some((managed_ctx, capacity, memory)) = CONTEXTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(context)
            .map(|ctx| (ctx.managed, ctx.capacity, ctx.memory.clone()))
        else {
            return 0;
        };
        // SAFETY: native Instance::create passes a valid format for the call.
        let format = unsafe { &*format };
        let bytes = instance_bytes(format.max_frames, format.channels, capacity);
        if bytes == 0 {
            return 0;
        }
        let Ok(reservation) = memory.reserve(
            AudioMemoryCategory::Dsp,
            size_of::<WebInstance>() as u64 + u64::from(bytes),
        ) else {
            return 0;
        };
        let managed = create(managed_ctx, format.max_frames, format.channels, format.sample_rate);
        if managed == 0 {
            return 0;
        }
        let Some(token) = INSTANCES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(WebInstance {
                managed,
                reservation: Some(reservation),
            })
        else {
            return 0;
        };
        // SAFETY: native Instance::create passes a writable instance slot.
        unsafe {
            output.write(token);
        }
        1
    })
}

unsafe extern "C" fn release_context(context: *mut u8) {
    acacia_scripting_core::abi::guard(|| {
        let _ = CONTEXTS.lock().unwrap_or_else(PoisonError::into_inner).remove(context);
    });
}

unsafe extern "C" fn destroy_instance(instance: *mut u8) {
    acacia_scripting_core::abi::guard(|| {
        let _ = INSTANCES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(instance);
    });
}

fn token(instance: *mut u8) -> Option<u32> {
    INSTANCES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(instance)
        .map(|entry| entry.managed)
}

unsafe extern "C" fn process_instance(instance: *mut u8, samples: *mut f32, count: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| token(instance).map_or(0, |id| process(id, samples as usize, count)))
}

unsafe extern "C" fn reset_instance(instance: *mut u8) -> u8 {
    acacia_scripting_core::abi::guard(|| token(instance).map_or(0, reset))
}

unsafe extern "C" fn latency_frames(instance: *mut u8, output: *mut u64) -> u8 {
    acacia_scripting_core::abi::guard(|| token(instance).map_or(0, |id| frames(id, false, output as usize)))
}

unsafe extern "C" fn tail_frames(instance: *mut u8, output: *mut u64) -> u8 {
    acacia_scripting_core::abi::guard(|| token(instance).map_or(0, |id| frames(id, true, output as usize)))
}

unsafe extern "C" fn set_parameter(instance: *mut u8, index: u32, value: *const sdk::FfiAudioProcessorValue) -> u8 {
    acacia_scripting_core::abi::guard(|| token(instance).map_or(0, |id| parameter(id, index, value as usize)))
}

pub(crate) unsafe extern "C" fn set_direction(instance: *mut u8, azimuth: f32, elevation: f32) -> u8 {
    acacia_scripting_core::abi::guard(|| token(instance).map_or(0, |id| direction(id, azimuth, elevation)))
}
