use super::mixer;
use crate::ffi_types::{FfiAudioBusInfo, FfiAudioBusMeter};
use crate::value;
use acacia_audio_core::{AudioError, BusId, VcaId};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};

fn missing_bus() -> AudioError {
    AudioError::InvalidBus("audio mixer bus not found".into())
}
fn missing_vca() -> AudioError {
    AudioError::InvalidParameter {
        name: "vca",
        reason: "audio mixer VCA not found",
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_count() -> i32 {
    acacia_scripting_core::abi::guard(|| mixer::read(|mixer| Ok(mixer.buses().len() as i32)).unwrap_or(-1))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_at(index: u32, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            mixer::read(|mixer| {
                mixer
                    .buses()
                    .get(index as usize)
                    .map(|bus| bus.id.0)
                    .ok_or_else(missing_bus)
            }),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_info(bus_id: u32, out: Out<'_, FfiAudioBusInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            mixer::read(|mixer| {
                let bus = mixer.bus(BusId(bus_id)).ok_or_else(missing_bus)?;
                Ok(FfiAudioBusInfo {
                    id: bus.id.0,
                    parent: bus.parent.map_or(0, |id| id.0),
                    vca: bus.vca.map_or(0, |id| id.0),
                    flags: u8::from(bus.parent.is_some()) | (u8::from(bus.vca.is_some()) << 1),
                })
            }),
        )
    })
}

/// Returns the required UTF-8 byte count, or -1 on failure; writes only when capacity suffices.
/// # Safety
/// `out` must be null or point to `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_get_bus_path(bus_id: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        mixer::read(|mixer| {
            let bus = mixer.bus(BusId(bus_id)).ok_or_else(missing_bus)?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(&bus.path, out))
        })
        .unwrap_or(-1)
    })
}

/// # Safety
/// `path` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_find_bus(path: *const u8, len: i32, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `path` as null or readable for `len` bytes,
        // as this export's contract states.
        let path = value::name("path", unsafe { abi::utf8(path, len) });
        let result =
            path.and_then(|path| mixer::read(|mixer| mixer.find_bus(path).map(|id| id.0).ok_or_else(missing_bus)));
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_meter(bus_id: u32, out: Out<'_, FfiAudioBusMeter>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            mixer::read(|mixer| {
                let meter = mixer.bus_meter(BusId(bus_id)).ok_or_else(missing_bus)?;
                Ok(FfiAudioBusMeter {
                    channels: meter.channels,
                    peak: meter.peak,
                    rms: meter.rms,
                })
            }),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_vca_count() -> i32 {
    acacia_scripting_core::abi::guard(|| mixer::read(|mixer| Ok(mixer.vcas().len() as i32)).unwrap_or(-1))
}

/// # Safety
/// `name` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_vca_find(name: *const u8, len: i32, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `len` bytes,
        // as this export's contract states.
        let name = value::name("name", unsafe { abi::utf8(name, len) });
        let result =
            name.and_then(|name| mixer::read(|mixer| mixer.find_vca(name).map(|id| id.0).ok_or_else(missing_vca)));
        value::write(out, result)
    })
}

/// Returns the required UTF-8 byte count, or -1 on failure; writes only when capacity suffices.
/// # Safety
/// `out` must be null or point to `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_vca_get_name(vca: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        mixer::read(|mixer| {
            let vca = mixer.vca(VcaId(vca)).ok_or_else(missing_vca)?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(&vca.name, out))
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_vca_get_volume(vca: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| {
        mixer::read(|mixer| mixer.vca(VcaId(vca)).map(|vca| vca.volume).ok_or_else(missing_vca)).unwrap_or(f32::NAN)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_vca_set_volume(vca: u32, volume: f32, fade_ms: u32, shape: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        mixer::mutate(|mixer| {
            mixer.set_vca_volume(
                VcaId(vca),
                volume,
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1000.0, shape)?,
            )
        })
    })
}
