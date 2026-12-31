use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use std::mem::MaybeUninit;
use std::sync::Arc;

use crate::ffi_types::FfiAudioGraphClip;
use acacia_core::AssetId;
use acacia_ffi_abi::{self as abi, ArgError, IdOut, Out};
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{alloc_asset_handle, loaded_asset};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::read_resource_optional;

use crate::value;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_audio_device::{AudioBanks, AudioSourceGraphDefinition};

const MAX_GRAPH_BYTES: usize = 4 * 1024 * 1024;
const MAX_GRAPH_CLIPS: usize = 1024;
const MAX_GRAPH_CLIP_KEY: u32 = 4096;

pub(super) fn decode(bytes: &[u8]) -> Result<AudioSourceGraphDefinition, StatusCode> {
    if bytes.is_empty() || bytes.len() > MAX_GRAPH_BYTES {
        return Err(value::invalid("graph binary data must contain 1..=4194304 bytes"));
    }
    AudioSourceGraphDefinition::from_runtime_bytes(bytes).map_err(|error| super::status_from_audio_error(error.into()))
}

/// Copies `bytes` into `out` when they all fit and returns their count; a
/// short buffer is left untouched.
pub(super) fn copy_bytes(bytes: &[u8], out: &mut [MaybeUninit<u8>]) -> Result<i32, StatusCode> {
    i32::try_from(abi::copy_exact(out, bytes).required)
        .map_err(|_| value::invalid("graph binary data exceeds the ABI length limit"))
}

#[derive(Clone)]
struct Binding<'a> {
    key: &'a str,
    clip: Arc<AudioClip>,
}
/// Resolved clip bindings in storage admitted from an audio memory owner.
pub(crate) struct Bindings<'a>(DspBuffer<Option<Binding<'a>>>);

/// Resolves each clip binding to its loaded clip, borrowing its key.
///
/// # Safety
///
/// Each binding's `key` must be readable for `key_length` bytes and stay
/// unchanged while the result lives.
pub(super) unsafe fn clip_bindings<'a>(
    bindings: &'a [FfiAudioGraphClip],
    memory: &AudioMemory,
) -> Result<Bindings<'a>, StatusCode> {
    if bindings.len() > MAX_GRAPH_CLIPS {
        return Err(value::invalid("invalid graph clip bindings"));
    }
    let mut assets: DspBuffer<Option<Binding<'a>>> =
        DspBuffer::filled(bindings.len(), None, memory).map_err(super::status_from_audio_error)?;
    for (index, binding) in bindings.iter().enumerate() {
        if binding.key_length == 0 || binding.key_length > MAX_GRAPH_CLIP_KEY {
            return Err(value::invalid("graph clip key length is outside 1..=4096"));
        }
        // SAFETY: the caller guarantees each key is readable for its
        // `key_length` bytes and unchanged while the result lives.
        let key = value::name("clips", unsafe { abi::utf8(binding.key, binding.key_length) })?;
        if key.contains('\0') || assets[..index].iter().flatten().any(|existing| existing.key == key) {
            return Err(value::invalid(
                "graph clip binding keys must be unique and contain no NUL",
            ));
        }
        assets[index] = Some(Binding {
            key,
            clip: super::clip::resolve_audio_clip_handle(binding.handle)?,
        });
    }
    Ok(Bindings(assets))
}

/// Returns the byte count of the encoded `AudioGraphLayout`, or -1 on error.
/// Writes only when capacity is sufficient. A zero sample rate checks topology
/// only; a positive rate also resolves every referenced clip against the
/// supplied bindings.
///
/// # Safety
/// `data` must be readable for `length` bytes and `clips` for `clip_count`
/// bindings, each binding's key for its `key_length` bytes. `out` must be null
/// or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source_graph_validate(
    data: *const u8,
    length: u32,
    sample_rate: u32,
    clips: *const FfiAudioGraphClip,
    clip_count: u32,
    out: *mut u8,
    capacity: u32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `data` readable for `length` bytes, as this
        // export's contract states.
        let data = unsafe { abi::slice(data, length) };
        // SAFETY: the caller passes `clips` readable for `clip_count` bindings,
        // as this export's contract states.
        let clips = unsafe { abi::slice(clips, clip_count) };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        let result = (|| {
            let definition = decode(data.map_err(|err| report("data", err))?)?;
            let bindings = clips.map_err(|err| report("clips", err))?;
            let out = out.map_err(|err| report("out", err))?;
            if sample_rate == 0 && !bindings.is_empty() {
                return Err(value::invalid("topology validation does not accept clip bindings"));
            }
            let banks = banks();
            let memory = banks.as_ref().map(AudioBanks::memory).unwrap_or_default();
            // SAFETY: the caller passes each binding's key readable for its
            // `key_length` bytes, as this export's contract states.
            let assets = unsafe { clip_bindings(bindings, &memory) }?;
            let processors = processors();
            let lookup = processors
                .as_ref()
                .map(|processors| processors as &dyn acacia_audio_source_graph::AudioEffectLookup);
            let layout = if sample_rate == 0 {
                definition.validate(lookup)
            } else {
                definition.validate_assets(lookup, sample_rate, |key| resolve(&assets, banks.as_ref(), key))
            }
            .map_err(|error| super::status_from_audio_error(error.into()))?;
            let layout = acacia_binary::to_value(&layout).map_err(|error| value::invalid(&error.to_string()))?;
            let bytes =
                acacia_binary::binary_value::encode(&layout).map_err(|error| value::invalid(&error.to_string()))?;
            copy_bytes(&bytes, out)
        })();
        result.unwrap_or(-1)
    })
}

/// Publishes a graph definition asset; clip resolution happens before playback.
/// Release its handle with acacia_asset_handle_release.
///
/// # Safety
/// `data` must be readable for `length` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source_graph_create(
    data: *const u8,
    length: u32,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `data` readable for `length` bytes, as this
        // export's contract states.
        let data = match unsafe { abi::slice(data, length) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let definition = match decode(data) {
            Ok(definition) => definition,
            Err(error) => return error,
        };
        let id = AssetId::new();
        let handle = Handle::new(id);
        acacia_loader::engine::handle_set_loading(&handle);
        if !acacia_loader::engine::handle_set_loaded(&handle, definition) {
            return value::invalid("graph definition could not be published");
        }
        out_id.write(*id.value().as_bytes());
        out_handle.write(alloc_asset_handle(UntypedHandle::from_typed(&handle)));
        StatusCode::Ok
    })
}

/// Returns required binary byte length or -1 on failure. No partial writes.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source_graph_read(handle: u64, out: *mut u8, capacity: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = match unsafe { abi::query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        let Some(graph) = loaded_asset::<AudioSourceGraphDefinition>(handle) else {
            value::invalid("handle is not a loaded source graph");
            return -1;
        };
        graph
            .to_runtime_bytes()
            .map_err(|error| super::status_from_audio_error(error.into()))
            .and_then(|bytes| copy_bytes(&bytes, out))
            .unwrap_or(-1)
    })
}

pub(super) fn banks() -> Option<AudioBanks> {
    crate::read_audio(|audio| audio.banks().clone()).ok()
}
pub(crate) fn resolve(bindings: &Bindings<'_>, banks: Option<&AudioBanks>, reference: &str) -> Option<Arc<AudioClip>> {
    bindings
        .0
        .iter()
        .flatten()
        .find(|binding| binding.key == reference)
        .map(|binding| Arc::clone(&binding.clip))
        .or_else(|| banks?.resolve::<AudioClip>(reference)?.ok()?.get())
}

pub(super) fn processors() -> Option<acacia_audio_device::processor::AudioProcessors> {
    read_resource_optional::<acacia_audio_device::processor::AudioProcessors, _>(Clone::clone).flatten()
}

#[cfg(test)]
#[path = "../tests/device/ffi/graph_bindings.rs"]
pub(crate) mod binding_tests;
