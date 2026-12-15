use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, OnceLock},
};

use crate::ffi_types::{FfiAudioVoiceMarker, FfiAudioVoiceStatus};
use acacia_scripting_core::{
    StatusCode, abi::Out, error_buffer::set_last_error, ffi::access::read_resource_optional, handle_ids::alloc_handle,
};

use crate::value;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_voice::voice::monitor::VoiceMonitor;

static MONITORS: OnceLock<Mutex<HashMap<u64, VoiceMonitor>>> = OnceLock::new();

fn monitors() -> Result<MutexGuard<'static, HashMap<u64, VoiceMonitor>>, StatusCode> {
    MONITORS.get_or_init(Mutex::default).lock().map_err(|_| {
        set_last_error("audio monitor registry is unavailable");
        StatusCode::InternalError
    })
}

fn monitor(handle: u64) -> Result<VoiceMonitor, StatusCode> {
    monitors()?
        .get(&handle)
        .cloned()
        .ok_or_else(|| value::invalid("audio monitor handle is invalid"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_monitor_acquire(voice_id: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let monitor = match read_resource_optional::<AudioState, _>(|state| state.voice_monitor(VoiceId(voice_id))) {
            Some(Some(Some(monitor))) => monitor,
            Some(Some(None)) => return value::invalid("audio voice monitor is unavailable"),
            _ => {
                set_last_error("audio state is unavailable");
                return StatusCode::InternalError;
            }
        };
        let mut registry = match monitors() {
            Ok(registry) => registry,
            Err(status) => return status,
        };
        let handle = alloc_handle();
        registry.insert(handle, monitor);
        value::write(out, Ok(handle))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_monitor_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let removed = match monitors() {
            Ok(mut registry) => registry.remove(&handle),
            Err(status) => return status,
        };
        if removed.is_some() {
            StatusCode::Ok
        } else {
            value::invalid("audio monitor handle is invalid")
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_monitor_read(handle: u64, out: Out<'_, FfiAudioVoiceStatus>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = monitor(handle).map(|monitor| {
            let status = monitor.read();
            FfiAudioVoiceStatus {
                dsp_sample: status.dsp_sample,
                position_seconds: monitor.position_seconds(),
                played_seconds: monitor.played_seconds(),
                dropped_markers: monitor.dropped_markers(),
                state: status.state as u8,
                sustaining: u8::from(monitor.sustaining()),
            }
        });
        value::write(out, result)
    })
}

/// Returns 1 for a marker, 0 for an empty queue, and -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_monitor_poll_marker(handle: u64, out: Out<'_, FfiAudioVoiceMarker>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(_) => return -1,
        };
        let result = monitor(handle).map(|monitor| {
            monitor.poll_marker().map(|marker| FfiAudioVoiceMarker {
                dsp_sample: marker.dsp_sample,
                index: marker.index,
            })
        });
        value::write_optional(out, result)
    })
}
