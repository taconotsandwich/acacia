use crate::conversions::modulator::encode;
use crate::conversions::modulator::resolve;
use crate::ffi_types::{FfiAudioModulator, FfiAudioModulatorHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};

use super::status_from_audio_error;
use crate::device::modulation;
use crate::value;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_voice::voice::modulation::ModulatorOwner;

fn missing_resource(status: StatusCode) -> StatusCode {
    set_last_error("AudioState resource or world not found");
    status
}

fn read<T>(operation: impl FnOnce(&AudioState) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    read_resource::<AudioState, _>(operation)
        .map_err(missing_resource)?
        .map_err(status_from_audio_error)
}

fn change<T>(operation: impl FnOnce(&mut AudioState) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    write_resource::<AudioState, _>(operation)
        .map_err(missing_resource)?
        .map_err(status_from_audio_error)
}

/// Replaces the voice modulator in `slot`; a null `modulator` clears it.
/// Writes the new installation handle to `out`, id zero when cleared. A null
/// `out` or any failure preserves the slot and output.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_modulator(
    voice: u32,
    slot: u32,
    modulator: In<'_, FfiAudioModulator>,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let modulator = match modulation::resolve_optional(modulator) {
            Ok(value) => value,
            Err(error) => return error,
        };
        value::write(
            out,
            change(|audio| audio.set_modulator(VoiceId(voice), slot as usize, modulator)).map(encode),
        )
    })
}

/// Writes the installation handle in `slot` to `out`. Id zero means an empty
/// slot.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_modulator(
    voice: u32,
    slot: u32,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            read(|audio| audio.modulator_handle(VoiceId(voice), slot as usize)).map(encode),
        )
    })
}

/// Replaces the bus modulator in `slot`; a null `modulator` clears it.
/// Writes the new installation handle to `out`, id zero when cleared. A null
/// `out` or any failure preserves the slot and output.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_set_modulator(
    bus: u32,
    slot: u32,
    modulator: In<'_, FfiAudioModulator>,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let modulator = match modulation::resolve_optional(modulator) {
            Ok(value) => value,
            Err(error) => return error,
        };
        value::write(
            out,
            crate::device::mixer::change(|mixer| mixer.set_modulator(BusId(bus), slot as usize, modulator)).map(encode),
        )
    })
}

/// Writes the bus installation handle in `slot` to `out`. Id zero means an
/// empty slot.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_modulator(
    bus: u32,
    slot: u32,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            crate::device::mixer::read(|mixer| mixer.modulator_handle(BusId(bus), slot as usize)).map(encode),
        )
    })
}

/// Writes the accepted definition behind a live handle to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_modulator_get(
    handle: In<'_, FfiAudioModulatorHandle>,
    out: Out<'_, FfiAudioModulator>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let handle = match resolve(handle) {
            Ok(handle) => handle,
            Err(error) => return error,
        };
        let result = match handle.owner {
            ModulatorOwner::Voice(_) => read(|audio| audio.modulator(handle)),
            ModulatorOwner::Event(_) => super::event::read(|events| events.modulator(handle)),
            ModulatorOwner::Bus(_) => crate::device::mixer::read(|mixer| mixer.modulator(handle)),
        };
        value::write(out, result.map(|value| modulation::encode(Some(value))))
    })
}

/// Removes the installation behind a live handle. Stale handles leave the
/// current slot intact.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_modulator_remove(handle: In<'_, FfiAudioModulatorHandle>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let handle = match resolve(handle) {
            Ok(handle) => handle,
            Err(error) => return error,
        };
        match handle.owner {
            ModulatorOwner::Voice(_) => change(|audio| audio.remove_modulator(handle)),
            ModulatorOwner::Event(_) => super::event::change(|events| events.remove_modulator(handle)),
            ModulatorOwner::Bus(_) => crate::device::mixer::change(|mixer| mixer.remove_modulator(handle)),
        }
        .map_or_else(|error| error, |()| StatusCode::Ok)
    })
}

/// Restarts or releases the installation behind a live handle.
fn control(handle: In<'_, FfiAudioModulatorHandle>, release: bool) -> StatusCode {
    let handle = match resolve(handle) {
        Ok(handle) => handle,
        Err(error) => return error,
    };
    match handle.owner {
        ModulatorOwner::Bus(_) => crate::device::mixer::change(|mixer| {
            if release {
                mixer.release_modulator(handle)
            } else {
                mixer.restart_modulator(handle)
            }
        }),
        ModulatorOwner::Voice(_) => change(|audio| {
            if release {
                audio.release_modulator(handle)
            } else {
                audio.restart_modulator(handle)
            }
        }),
        ModulatorOwner::Event(_) => super::event::change(|events| {
            if release {
                events.release_modulator(handle)
            } else {
                events.restart_modulator(handle)
            }
        }),
    }
    .map_or_else(|error| error, |()| StatusCode::Ok)
}

/// Reset phase/seed/history and retrigger AHDSR, preserving handle and transport.
/// Event controls affect current voices and retry delivery under queue pressure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_modulator_restart(handle: In<'_, FfiAudioModulatorHandle>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| control(handle, false))
}

/// Release AHDSR from its current level. Other kinds reject release. Preserves
/// transport; event controls affect current voices, not future starts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_modulator_release(handle: In<'_, FfiAudioModulatorHandle>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| control(handle, true))
}
