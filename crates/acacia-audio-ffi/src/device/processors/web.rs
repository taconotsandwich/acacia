use core::mem::MaybeUninit;

use acacia_scripting_core::abi::Out;
use wasm_bindgen::prelude::*;

use super::{change, processor_name, sdk, value};
use crate::device::web_processor::{self as web, PendingContext};
use acacia_audio_effects::dsp::{MAX_DSP_DATA_BYTES, MAX_DSP_PARAMETERS};

/// The u64 output a browser registration passed as a Rust-memory address.
///
/// # Safety
/// `output` is not null and addresses a writable, aligned u64 that nothing else
/// touches for the call.
unsafe fn rust_output<'a>(output: usize) -> Out<'a, u64> {
    // SAFETY: the caller passes a writable, aligned and unshared u64 slot.
    Out::from(unsafe { &mut *(output as *mut MaybeUninit<u64>) })
}

/// Register metadata copied into Rust memory with an opaque managed descriptor.
///
/// # Safety
/// Name, parameter metadata and output are valid Rust-memory ranges. The
/// managed descriptor remains readable during this synchronous call.
#[wasm_bindgen]
pub unsafe fn register_web_audio_dsp(
    name: usize,
    name_len: i32,
    parameters: usize,
    count: u32,
    managed: u32,
    output: usize,
) -> i32 {
    if output == 0 || managed == 0 || count as usize > MAX_DSP_PARAMETERS || (count != 0 && parameters == 0) {
        return value::invalid("invalid managed DSP registration") as i32;
    }
    // SAFETY: the caller passes `name` readable for `name_len` bytes, as this
    // export's contract states.
    let name = match unsafe { processor_name(name as *const u8, name_len) } {
        Ok(name) => name,
        Err(error) => return error as i32,
    };
    // SAFETY: the caller passes `parameters` readable for `count` items, as
    // this export's contract states.
    let input =
        match unsafe { acacia_scripting_core::abi::slice(parameters as *const sdk::FfiAudioProcessorParameter, count) }
        {
            Ok(input) => input,
            Err(_) => return value::invalid("invalid managed DSP parameter slice") as i32,
        };
    let capacity = input
        .iter()
        .filter(|p| p.info.shape == 3)
        .map(|p| p.info.data_max_bytes)
        .max()
        .unwrap_or(0);
    if capacity as usize > MAX_DSP_DATA_BYTES {
        return value::invalid("managed processor data capacity exceeds the limit") as i32;
    }
    let result = change(|registry, audio| {
        let context = PendingContext::new(managed, 0, capacity, u32::from(count != 0), audio.memory())?;
        let descriptor = sdk::FfiAudioDspDescriptor {
            processor: context.descriptor(true),
            parameters: parameters as *const sdk::FfiAudioProcessorParameter,
            parameter_count: count,
        };
        // SAFETY: the descriptor's metadata stays readable for this call and
        // its callbacks obey the SDK contract through the managed context.
        let id = unsafe { registry.register_dsp(name, &descriptor, &audio.memory())? };
        context.accept();
        Ok(id.0)
    });
    // SAFETY: `output` is not null and the caller passes it writable, as this
    // export's contract states.
    value::write(unsafe { rust_output(output) }, result) as i32
}

/// Register a spatializer without transferring managed function-table indices.
///
/// # Safety
/// Name and output are valid Rust-memory ranges. The managed descriptor remains
/// readable during this call and direction is an index in its managed table.
#[wasm_bindgen]
pub unsafe fn register_web_audio_spatializer(
    name: usize,
    name_len: i32,
    managed: u32,
    direction: u32,
    output: usize,
) -> i32 {
    if output == 0 || managed == 0 || direction == 0 {
        return value::invalid("invalid managed spatializer registration") as i32;
    }
    // SAFETY: the caller passes `name` readable for `name_len` bytes, as this
    // export's contract states.
    let name = match unsafe { processor_name(name as *const u8, name_len) } {
        Ok(name) => name,
        Err(error) => return error as i32,
    };
    let result = change(|registry, audio| {
        let context = PendingContext::new(managed, direction, 0, 2, audio.memory())?;
        let descriptor = sdk::FfiAudioSpatializerDescriptor {
            processor: context.descriptor(false),
            set_direction: Some(web::set_direction),
        };
        // SAFETY: the descriptor stays readable for this call and its
        // callbacks obey the SDK contract through the managed context.
        let id = unsafe { registry.register_spatializer(audio, name, &descriptor)? };
        context.accept();
        Ok(id.0)
    });
    // SAFETY: `output` is not null and the caller passes it writable, as this
    // export's contract states.
    value::write(unsafe { rust_output(output) }, result) as i32
}
