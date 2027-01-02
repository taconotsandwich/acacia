use crate::ffi_types::{FfiAudioBankInfo, FfiAudioSampleMemory};
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{self as abi, ArgError, IdOut, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{alloc_asset_handle, asset_handles};
use acacia_scripting_core::error_buffer::report;

use super::status_from_audio_error;
use crate::conversions::IntoFfi;
use crate::value;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_bank::{AudioBank, AudioBankLoadOptions};
use acacia_audio_core::{AudioClipLoadType, AudioCodec, AudioError};
use acacia_audio_device::{AudioBankAsset, AudioBanks};

pub mod residency;
pub use residency::{acacia_audio_bank_release_lease, acacia_audio_bank_retain};

fn read<T>(operation: impl FnOnce(&AudioBanks) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    crate::read_audio(|audio| operation(audio.banks())).and_then(|result| result.map_err(status_from_audio_error))
}

/// # Safety
/// Name holds `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_create(name: *const u8, len: i32, id: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if id.is_null() {
            return report("id", ArgError::Null { len: None });
        }
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) })
            .and_then(|name| read(|banks| banks.create(name).map(|id| id.raw())));
        value::write(id, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_unload(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read(|banks| banks.unload(AudioBank::from_raw(id))).map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_set_pinned(id: u64, pinned: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if pinned > 1 {
            return value::invalid("bank pinned flag must be zero or one");
        }
        read(|banks| banks.set_pinned(AudioBank::from_raw(id), pinned != 0))
            .map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_get_info(id: u64, out: Out<'_, FfiAudioBankInfo>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            read(|banks| {
                banks.info(AudioBank::from_raw(id)).map(|info| FfiAudioBankInfo {
                    id: info.id.raw(),
                    asset_count: info.asset_count as u32,
                    pinned: u8::from(info.pinned),
                    residency_leases: info.residency_leases,
                    unloading: u8::from(info.unloading),
                })
            }),
        )
    })
}

/// # Safety
/// Non-null `out` holds `capacity` bytes. Returns required UTF-8 bytes or -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_get_name(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        read(|banks| Ok(value::copy_text(&banks.info(AudioBank::from_raw(id))?.name, out))).unwrap_or(-1)
    })
}

/// Newline-separated names; bank names cannot contain control characters.
/// # Safety
/// Non-null `out` holds `capacity` bytes. Returns required UTF-8 bytes or -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_get_asset_names(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        read(|banks| {
            Ok(value::copy_text(
                &banks.asset_names(AudioBank::from_raw(id))?.join("\n"),
                out,
            ))
        })
        .unwrap_or(-1)
    })
}

/// Writes the bank count to `count`. With nonzero capacity, also writes every
/// bank ID to `ids`, refusing a capacity below the count.
///
/// # Safety
/// With nonzero `capacity`, `ids` points to that many writable IDs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_list(ids: *mut u64, capacity: u32, count: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `ids` as writable for `capacity` IDs, or a
        // zero capacity, as this export's contract states.
        let ids = match unsafe { abi::out_slice(ids, capacity) } {
            Ok(ids) => ids,
            Err(err) => return report("ids", err),
        };
        if count.is_null() {
            return report("count", ArgError::Null { len: None });
        }
        let listed = read(|banks| {
            let list: Vec<u64> = banks.list().iter().map(|bank| bank.raw()).collect();
            if !ids.is_empty() && !abi::copy_exact(ids, &list).is_complete() {
                return Err(acacia_audio_bank::invalid("bank list capacity is too small"));
            }
            Ok(list.len() as u32)
        });
        value::write(count, listed)
    })
}

/// # Safety
/// Name holds `len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_insert_asset(id: u64, name: *const u8, len: i32, handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) }).and_then(|name| {
            let entry = asset_handles()
                .get(&handle)
                .ok_or_else(|| value::invalid("invalid bank asset handle"))?;
            let asset = AudioBankAsset::try_from(entry.handle()).map_err(status_from_audio_error)?;
            drop(entry);
            read(|banks| banks.insert(AudioBank::from_raw(id), name, asset))
        });
        result.map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// Writes the asset's 16 UUID bytes and an owned asset handle when the entry
/// has `kind`. Release the returned handle normally.
///
/// # Safety
/// Name holds `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_get_asset(
    id: u64,
    name: *const u8,
    len: i32,
    kind: u8,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) }).and_then(|name| {
            read(|banks| {
                let asset = banks.entry(AudioBank::from_raw(id), name)?;
                if asset.kind() as u8 != kind {
                    return Err(acacia_audio_bank::invalid("bank asset type does not match"));
                }
                Ok(asset.handle())
            })
        });
        match result {
            Ok(handle) => {
                out_id.write(*handle.id().value().as_bytes());
                out_handle.write(alloc_asset_handle(handle));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// Name holds `len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_remove_asset(id: u64, name: *const u8, len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) })
            .and_then(|name| read(|banks| banks.remove_asset(AudioBank::from_raw(id), name)));
        result.map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// # Safety
/// Name holds `len` readable bytes and non-null output holds `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_asset_reference(
    id: u64,
    name: *const u8,
    len: i32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let Ok(name) = value::name("name", unsafe { abi::utf8(name, len) }) else {
            return -1;
        };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        read(|banks| {
            Ok(value::copy_text(
                &banks.asset_reference(AudioBank::from_raw(id), name)?,
                out,
            ))
        })
        .unwrap_or(-1)
    })
}

fn options(codec: u8, load_type: u8, max_frames: u64) -> Result<AudioBankLoadOptions, StatusCode> {
    let codec = match codec {
        0 => AudioCodec::Wav,
        1 => AudioCodec::Vorbis,
        2 => AudioCodec::Opus,
        3 => AudioCodec::Flac,
        4 => AudioCodec::Qoa,
        5 => AudioCodec::Mp3,
        _ => return Err(value::invalid("unknown audio codec")),
    };
    let load_type = match load_type {
        0 => AudioClipLoadType::Buffer,
        1 => AudioClipLoadType::Streaming,
        _ => return Err(value::invalid("unknown audio load type")),
    };
    Ok(AudioBankLoadOptions {
        codec,
        load_type,
        max_frames,
    })
}

/// # Safety
/// Name and path hold their declared number of readable UTF-8 bytes.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_load_file(
    id: u64,
    name: *const u8,
    len: i32,
    path: *const u8,
    path_len: i32,
    codec: u8,
    load_type: u8,
    max_frames: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) }).and_then(|name| {
            // SAFETY: the caller passes `path` as readable for `path_len` bytes,
            // as this export's contract states.
            let path = value::name("path", unsafe { abi::utf8(path, path_len) })?;
            let options = options(codec, load_type, max_frames)?;
            read(|banks| {
                banks.load_clip(
                    AudioBank::from_raw(id),
                    name,
                    acacia_audio_codec::stream::source::StreamSource::Path(std::path::Path::new(path).into()),
                    options,
                )
            })
        });
        result.map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// # Safety
/// Name and encoded data hold their declared readable byte counts.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_load_bytes(
    id: u64,
    name: *const u8,
    len: i32,
    bytes: *const u8,
    byte_count: u32,
    codec: u8,
    load_type: u8,
    max_frames: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `bytes` as readable for `byte_count` bytes, as
        // this export's contract states.
        let bytes = match unsafe { abi::slice(bytes, byte_count) } {
            Ok([]) => return value::invalid("bank encoded source is empty or too large"),
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) }).and_then(|name| {
            let options = options(codec, load_type, max_frames)?;
            read(|banks| {
                acacia_audio_bank::engine::load_clip_bytes(banks, AudioBank::from_raw(id), name, bytes, options)
            })
        });
        result.map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// A null `out` is refused without trimming.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_trim(target_bytes: u64, out: Out<'_, FfiAudioSampleMemory>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        value::write(
            out,
            read(|banks| {
                banks.trim(target_bytes);
                Ok(banks.memory().samples().into_ffi())
            }),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_sample_bytes(handle: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            super::clip::resolve_audio_clip_handle(handle).map(|clip| clip.sample_bytes()),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_frames(handle: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            super::clip::resolve_audio_clip_handle(handle).map(|clip| clip.frames),
        )
    })
}

/// # Safety
/// Name holds `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bank_get_asset_kind(
    id: u64,
    name: *const u8,
    len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `name` as readable for `len` bytes, as this
        // export's contract states.
        let result = value::name("name", unsafe { abi::utf8(name, len) })
            .and_then(|name| read(|banks| banks.asset_kind(AudioBank::from_raw(id), name).map(|kind| kind as u8)));
        value::write(out, result)
    })
}
