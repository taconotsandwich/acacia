use super::*;
use acacia_audio_mixer::processor::plugin::AudioPluginId;
use acacia_audio_mixer::processor::plugin::AudioProcessorRegistryInternal;

/// # Safety
/// `path` must contain `path_len` readable UTF-8 bytes. The explicitly
/// selected library and its callbacks must satisfy the SDK contract.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_plugin_load(path: *const u8, path_len: i32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `path` readable for `path_len` bytes, as this
        // export's contract states.
        let path = match value::name("path", unsafe { abi::utf8(path, path_len) }) {
            Ok(path) => path,
            Err(status) => return status,
        };
        let result = change(|registry, audio| {
            // SAFETY: the caller selects a library obeying the SDK contract, as
            // this export's contract states.
            unsafe { registry.load_plugin(audio, std::path::Path::new(path)) }.map(|id| id.0)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_plugin_unload(id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        change(|registry, audio| registry.take_plugin(audio, AudioPluginId(id)))
            .map(drop)
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_plugin_get_count() -> i32 {
    acacia_scripting_core::abi::guard(|| read(|registry| Ok(registry.plugins().len() as i32)).unwrap_or(-1))
}

/// Failed queries leave `out` untouched.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_plugin_get_at(index: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = read(|registry| {
            registry
                .plugins()
                .nth(index as usize)
                .map(|(id, _)| id.0)
                .ok_or(AudioError::InvalidParameter {
                    name: "index",
                    reason: "plugin index out of range",
                })
        });
        value::write(out, result)
    })
}

/// Returns the required length; an undersized buffer is untouched.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_plugin_get_name(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(|registry| {
            let plugin = registry.plugin(AudioPluginId(id))?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(plugin.name(), out))
        })
        .unwrap_or(-1)
    })
}

/// Returns the required UTF-8 length; an undersized buffer is untouched.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_plugin_get_path(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(|registry| {
            let path = registry
                .plugin(AudioPluginId(id))?
                .path()
                .to_str()
                .ok_or(AudioError::InvalidParameter {
                    name: "path",
                    reason: "native audio plugin path is not UTF-8",
                })?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(path, out))
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_plugin_get_processor_count(id: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(|registry| {
            registry
                .plugin(AudioPluginId(id))
                .map(|plugin| plugin.processors().len() as i32)
        })
        .unwrap_or(-1)
    })
}

/// The processor may have been explicitly unregistered. Failed queries leave
/// `out` untouched.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_plugin_get_processor_at(id: u64, index: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = read(|registry| {
            registry
                .plugin(AudioPluginId(id))?
                .processors()
                .nth(index as usize)
                .map(|id| id.0)
                .ok_or(AudioError::InvalidParameter {
                    name: "index",
                    reason: "plugin processor index out of range",
                })
        });
        value::write(out, result)
    })
}
