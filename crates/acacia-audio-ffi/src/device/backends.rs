use crate::ffi_types::FfiAudioBackendInfo;
use acacia_scripting_core::abi;
use acacia_scripting_core::error_buffer::report;

/// Return the required entry count. Write the complete snapshot only when capacity
/// is sufficient. A zero capacity queries the count without probing hosts.
///
/// # Safety
/// `out` must be null or point to `capacity` writable entries.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_backends_list(out: *mut FfiAudioBackendInfo, capacity: u32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let count = acacia_audio_mixer::backend::AudioBackend::ALL.len();
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // entries, as this export's contract states.
        let out = match unsafe { abi::out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        if out.len() < count {
            return count as i32;
        }
        for (slot, info) in out
            .iter_mut()
            .zip(acacia_audio_mixer::backend::AudioBackend::enumerate())
        {
            slot.write(FfiAudioBackendInfo {
                backend: info.backend as u8,
                compiled: u8::from(info.compiled),
                available: u8::from(info.available),
                is_default: u8::from(info.is_default),
                input: u8::from(info.input),
                output: u8::from(info.output),
                server_controls_rate_and_buffer: u8::from(info.server_controls_rate_and_buffer),
                shared_duplex_rate_and_buffer: u8::from(info.shared_duplex_rate_and_buffer),
                external_port_routing: u8::from(info.external_port_routing),
            });
        }
        count as i32
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_backends.rs"]
pub(crate) mod tests;
