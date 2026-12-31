use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use std::collections::BTreeMap;

use acacia_ffi_abi as abi;
use acacia_scripting_core::error_buffer::report;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::value;
use acacia_audio_core::GraphError;
use acacia_audio_device::AudioSourceGraphDefinition;
use acacia_audio_source_graph::AudioGraphPin;
use acacia_audio_source_graph::GraphComposition;
use acacia_audio_source_graph::GraphPreset;

const MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ComposeRequest {
    definition: AudioSourceGraphDefinition,
    subgraph: AudioSourceGraphDefinition,
    namespace: String,
    #[serde(default)]
    bindings: BTreeMap<String, AudioGraphPin>,
    #[serde(default)]
    preset: GraphPreset,
}

#[derive(serde::Serialize)]
struct ComposeResult {
    definition: AudioSourceGraphDefinition,
    composition: GraphComposition,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetRequest {
    definition: AudioSourceGraphDefinition,
    preset: GraphPreset,
}

/// Decodes the binary request in `data`, applies `apply`, and copies the
/// encoded result into `out` when it all fits. Returns the result's byte
/// count, or -1 on error.
///
/// # Safety
/// `data` must be readable for `length` bytes, and `out` null or writable for
/// `capacity` bytes.
unsafe fn transform<T: DeserializeOwned, R: Serialize>(
    data: *const u8,
    length: u32,
    out: *mut u8,
    capacity: u32,
    apply: impl FnOnce(T) -> Result<R, GraphError>,
) -> i32 {
    // SAFETY: the caller passes `data` readable for `length` bytes.
    let data = unsafe { abi::slice(data, length) };
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes.
    let out = unsafe { abi::query_out_slice(out, capacity) };
    let result = (|| {
        let bytes = data.map_err(|err| report("data", err))?;
        let out = out.map_err(|err| report("out", err))?;
        if bytes.is_empty() || bytes.len() > MAX_REQUEST_BYTES {
            return Err(value::invalid("graph request must contain 1..=4194304 bytes"));
        }
        let request = acacia_binary::binary_value::decode(bytes).map_err(|error| value::invalid(&error.to_string()))?;
        let request = acacia_binary::from_value(request).map_err(|error| value::invalid(&error.to_string()))?;
        let result = apply(request).map_err(|error| value::status_from_audio_error(error.into()))?;
        let result = acacia_binary::to_value(&result).map_err(|error| value::invalid(&error.to_string()))?;
        let bytes = acacia_binary::binary_value::encode(&result).map_err(|error| value::invalid(&error.to_string()))?;
        super::source_graph::copy_bytes(&bytes, out)
    })();
    result.unwrap_or(-1)
}

/// Accepts a binary table with definition, subgraph, namespace, bindings and
/// preset. Returns a table with the composed definition and composition maps.
/// The parent definition may be unfinished. Returns required bytes or -1;
/// insufficient capacity never writes a partial result.
///
/// # Safety
/// `data` must be readable for `length` bytes; `out` must be null or writable
/// for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source_graph_compose(
    data: *const u8,
    length: u32,
    out: *mut u8,
    capacity: u32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller upholds this export's contract, which is
        // `transform`'s.
        unsafe {
            transform(data, length, out, capacity, |mut request: ComposeRequest| {
                let composition = request.definition.compose(
                    &request.namespace,
                    &request.subgraph,
                    &request.bindings,
                    &request.preset,
                )?;
                Ok(ComposeResult {
                    definition: request.definition,
                    composition,
                })
            })
        }
    })
}

/// Accepts a binary table with definition and preset and returns the copied
/// definition with checked defaults. Returns required bytes or -1, no partial
/// writes.
///
/// # Safety
/// `data` must be readable for `length` bytes; `out` must be null or writable
/// for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source_graph_preset(
    data: *const u8,
    length: u32,
    out: *mut u8,
    capacity: u32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller upholds this export's contract, which is
        // `transform`'s.
        unsafe {
            transform(data, length, out, capacity, |request: PresetRequest| {
                request.definition.with_preset(&request.preset)
            })
        }
    })
}
