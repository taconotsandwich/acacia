use super::{mixer, value};
use crate::{AudioError, BusId, VcaId};
use acacia_scripting_core::{FfiAudioBusInfo, FfiAudioBusMeter, StatusCode};

fn missing_bus() -> AudioError {
    AudioError::InvalidBus("audio mixer bus not found".into())
}
fn missing_vca() -> AudioError {
    AudioError::InvalidParameter {
        name: "vca",
        reason: "audio mixer VCA not found",
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_count() -> i32 {
    mixer::read(|mixer| Ok(mixer.buses().len() as i32)).unwrap_or(-1)
}

/// # Safety
/// `out` must be null or point to a writable bus identifier.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_get_bus_at(index: u32, out: *mut u32) -> StatusCode {
    unsafe {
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
    }
}

/// # Safety
/// `out` must be null or point to writable bus metadata.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_get_bus_info(
    bus_id: u32,
    out: *mut FfiAudioBusInfo,
) -> StatusCode {
    unsafe {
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
    }
}

/// Returns the required UTF-8 byte count, or -1 on failure; writes only when capacity suffices.
/// # Safety
/// `out` must be null or point to `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_get_bus_path(
    bus_id: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    mixer::read(|mixer| {
        let bus = mixer.bus(BusId(bus_id)).ok_or_else(missing_bus)?;
        Ok(unsafe { value::copy_text(&bus.path, out, capacity) })
    })
    .unwrap_or(-1)
}

/// # Safety
/// `path` must point to `len` readable bytes, and `out` to a writable identifier, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_find_bus(
    path: *const u8,
    len: i32,
    out: *mut u32,
) -> StatusCode {
    let result = unsafe { value::name(path, len) }.and_then(|path| {
        mixer::read(|mixer| mixer.find_bus(path).map(|id| id.0).ok_or_else(missing_bus))
    });
    unsafe { value::write(out, result) }
}

/// # Safety
/// `out` must be null or point to a writable meter snapshot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_get_bus_meter(
    bus_id: u32,
    out: *mut FfiAudioBusMeter,
) -> StatusCode {
    unsafe {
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
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_vca_count() -> i32 {
    mixer::read(|mixer| Ok(mixer.vcas().len() as i32)).unwrap_or(-1)
}

/// # Safety
/// `name` must point to `len` readable bytes, and `out` to a writable identifier, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_vca_find(
    name: *const u8,
    len: i32,
    out: *mut u32,
) -> StatusCode {
    let result = unsafe { value::name(name, len) }.and_then(|name| {
        mixer::read(|mixer| mixer.find_vca(name).map(|id| id.0).ok_or_else(missing_vca))
    });
    unsafe { value::write(out, result) }
}

/// Returns the required UTF-8 byte count, or -1 on failure; writes only when capacity suffices.
/// # Safety
/// `out` must be null or point to `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_vca_get_name(vca: u32, out: *mut u8, capacity: i32) -> i32 {
    mixer::read(|mixer| {
        let vca = mixer.vca(VcaId(vca)).ok_or_else(missing_vca)?;
        Ok(unsafe { value::copy_text(&vca.name, out, capacity) })
    })
    .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_vca_get_volume(vca: u32) -> f32 {
    mixer::read(|mixer| {
        mixer
            .vca(VcaId(vca))
            .map(|vca| vca.volume)
            .ok_or_else(missing_vca)
    })
    .unwrap_or(f32::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_vca_set_volume(
    vca: u32,
    volume: f32,
    fade_ms: u32,
    shape: u8,
) -> StatusCode {
    mixer::mutate(|mixer| {
        mixer.set_vca_volume(
            VcaId(vca),
            volume,
            super::options::resolve_fade(fade_ms as f32 / 1000.0, shape)?,
        )
    })
}
