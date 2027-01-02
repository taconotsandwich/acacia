use super::status_from_audio_error;
use crate::conversions::IntoFfi;
use crate::ffi_types::{FfiAudioEffectHandle, FfiAudioProcessorInfo};
use crate::value;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::{AudioMixer, AudioState, processor::AudioProcessorRegistry, processor::AudioProcessors};
use acacia_audio_mixer::{
    processor::registry::AudioProcessor, processor::registry::AudioProcessorId, processor::registry::AudioProcessorKind,
};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_plugin_api as sdk;
use acacia_ffi_abi::{self as abi, In, Out};
use acacia_scripting_core::{
    StatusCode,
    error_buffer::{report, set_last_error},
    ffi::access::{read_resource_optional, write_world},
};

pub mod parameters;
pub use parameters::{
    acacia_audio_processor_get_param_data_default, acacia_audio_processor_get_param_info,
    acacia_audio_processor_get_param_name,
};

pub mod plugins;
pub use plugins::{
    acacia_audio_plugin_get_at, acacia_audio_plugin_get_count, acacia_audio_plugin_get_name,
    acacia_audio_plugin_get_path, acacia_audio_plugin_get_processor_at, acacia_audio_plugin_get_processor_count,
    acacia_audio_plugin_load, acacia_audio_plugin_unload,
};

#[cfg(target_arch = "wasm32")]
pub mod web;

const MAX_NAME_BYTES: i32 = 256;

fn missing() -> StatusCode {
    set_last_error("audio processor registry or required audio resource not found");
    StatusCode::InternalError
}

fn read<T>(operation: impl FnOnce(&AudioProcessorRegistry) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    read_resource_optional::<AudioProcessors, _>(|processors| operation(&processors.lock()))
        .flatten()
        .ok_or_else(missing)?
        .map_err(status_from_audio_error)
}

fn change<T>(
    operation: impl FnOnce(&mut AudioProcessorRegistry, &mut AudioState) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    write_world(|world| {
        let resources = world.resources();
        let processors = resources.borrow::<AudioProcessors>()?;
        let mut registry = processors.lock();
        let mut audio = resources.borrow_mut::<acacia_audio_device::Audio>()?;
        let state = AudioState::of_mut(&mut audio);
        Some(
            state
                .bind_processors(&processors)
                .and_then(|()| operation(&mut registry, state)),
        )
    })
    .flatten()
    .ok_or_else(missing)?
    .map_err(status_from_audio_error)
}

/// The processor name a script passed: nonempty UTF-8 of at most 256 bytes.
///
/// # Safety
/// `name` must be null or readable for `name_len` bytes.
unsafe fn processor_name<'a>(name: *const u8, name_len: i32) -> Result<&'a str, StatusCode> {
    if name_len > MAX_NAME_BYTES {
        return Err(value::invalid("processor name must contain 1..256 bytes"));
    }
    // SAFETY: the caller passes `name` as null or readable for `name_len`
    // bytes, as this function's contract states.
    value::name("name", unsafe { abi::utf8(name, name_len) })
}

/// Context ownership transfers only on success. All descriptor data is copied.
///
/// # Safety
/// `name` must be readable for `name_len` bytes and the descriptor's pointers
/// readable. Callbacks must satisfy the processor SDK's thread, lifetime and
/// no-unwind contract.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_processor_register_effect(
    name: *const u8,
    name_len: i32,
    descriptor: In<'_, sdk::FfiAudioEffectDescriptor>,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let descriptor = match abi::required(descriptor) {
            Ok(descriptor) => descriptor,
            Err(err) => return report("descriptor", err),
        };
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `name` readable for `name_len` bytes, as this
        // export's contract states.
        let name = match unsafe { processor_name(name, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let result = change(|registry, audio| {
            // SAFETY: the caller passes a descriptor obeying the SDK contract, as
            // this export's contract states.
            unsafe { registry.register_effect(name, descriptor, &audio.memory()) }.map(|id| id.0)
        });
        value::write(out, result)
    })
}

/// Context ownership transfers only on success. The spatializer becomes
/// selectable by its registered name; existing voices keep their renderers.
///
/// # Safety
/// `name` must be readable for `name_len` bytes and the descriptor's pointers
/// readable. Callbacks must satisfy the processor SDK's thread, lifetime and
/// no-unwind contract.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_processor_register_spatializer(
    name: *const u8,
    name_len: i32,
    descriptor: In<'_, sdk::FfiAudioSpatializerDescriptor>,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let descriptor = match abi::required(descriptor) {
            Ok(descriptor) => descriptor,
            Err(err) => return report("descriptor", err),
        };
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `name` readable for `name_len` bytes, as this
        // export's contract states.
        let name = match unsafe { processor_name(name, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let result = change(|registry, audio| {
            // SAFETY: the caller passes a descriptor obeying the SDK contract, as
            // this export's contract states.
            unsafe { registry.register_spatializer(audio, name, descriptor) }.map(|id| id.0)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_processor_unregister(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // Release the removed lease after the world/resource guards are gone.
        // Live/queued instances still retain their own registration lease.
        change(|registry, audio| registry.unregister(audio, AudioProcessorId(id)))
            .map(drop)
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

fn info(id: AudioProcessorId, processor: &AudioProcessor) -> FfiAudioProcessorInfo {
    FfiAudioProcessorInfo {
        id: id.0,
        faults: processor.fault_count(),
        live_instances: processor.live_instances() as u64,
        kind: match processor.kind() {
            AudioProcessorKind::Effect => 0,
            AudioProcessorKind::Spatializer => 1,
        },
        parameter_count: match processor {
            AudioProcessor::Effect(factory) => factory.parameters().len() as u32,
            AudioProcessor::Spatializer(_) => 0,
        },
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_processor_get_count() -> i32 {
    acacia_ffi_abi::guard(|| read(|registry| Ok(registry.iter().len() as i32)).unwrap_or(-1))
}

/// Failed queries leave `out` untouched.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_processor_get_info(id: u64, out: Out<'_, FfiAudioProcessorInfo>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = AudioProcessorId(id);
        value::write(
            out,
            read(|registry| registry.get(id).map(|processor| info(id, processor))),
        )
    })
}

/// `index` is in registration order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_processor_get_at(index: u32, out: Out<'_, FfiAudioProcessorInfo>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = read(|registry| {
            registry
                .iter()
                .nth(index as usize)
                .map(|(id, processor)| info(id, processor))
                .ok_or(AudioError::InvalidParameter {
                    name: "index",
                    reason: "processor index out of range",
                })
        });
        value::write(out, result)
    })
}

/// Returns 1 if found, 0 if absent and -1 on failure.
///
/// # Safety
/// `name` must be readable for `name_len` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_processor_find(name: *const u8, name_len: i32, out: Out<'_, u64>) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` readable for `name_len` bytes, as this
        // export's contract states.
        let Ok(name) = (unsafe { processor_name(name, name_len) }) else {
            return -1;
        };
        value::write_optional(out, read(|registry| Ok(registry.find(name).map(|id| id.0))))
    })
}

/// Returns the required length; an undersized buffer is untouched.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_processor_get_name(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        read(|registry| {
            let processor = registry.get(AudioProcessorId(id))?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(processor.name(), out))
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_add_processor(bus: u32, id: u64, out: Out<'_, FfiAudioEffectHandle>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = write_world(|world| {
            let resources = world.resources();
            let processors = resources.borrow::<AudioProcessors>()?;
            let factory = processors
                .lock()
                .get(AudioProcessorId(id))
                .and_then(AudioProcessor::effect)
                .cloned();
            let mut mixer = resources.borrow_mut::<AudioMixer>()?;
            Some(
                factory
                    .and_then(|factory| mixer.add_native_effect(AudioBusId::from_raw(bus), &factory))
                    .map(IntoFfi::into_ffi),
            )
        })
        .flatten()
        .ok_or_else(missing)
        .and_then(|result| result.map_err(status_from_audio_error));
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_add_processor(
    voice: u32,
    id: u64,
    out: Out<'_, FfiAudioEffectHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = write_world(|world| {
            let resources = world.resources();
            let processors = resources.borrow::<AudioProcessors>()?;
            let mut audio = resources.borrow_mut::<acacia_audio_device::Audio>()?;
            let state = AudioState::of_mut(&mut audio);
            let factory = processors
                .lock()
                .get(AudioProcessorId(id))
                .and_then(AudioProcessor::effect)
                .cloned();
            Some(
                state
                    .bind_processors(&processors)
                    .and(factory)
                    .and_then(|factory| state.add_native_effect(AudioVoiceId::from_raw(voice), &factory))
                    .map(IntoFfi::into_ffi),
            )
        })
        .flatten()
        .ok_or_else(missing)
        .and_then(|result| result.map_err(status_from_audio_error));
        value::write(out, result)
    })
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "../tests/device/processor_plugin.rs"]
mod plugin_tests;
