use crate::conversions::modulator::encode;
use crate::conversions::modulator::resolve;
use crate::ffi_types::{FfiAudioModulator, FfiAudioModulatorHandle};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ffi_abi::{In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

use super::status_from_audio_error;
use crate::device::modulation;
use crate::value;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_voice::voice::modulation::AudioModulatorOwner;

fn missing_resource(status: StatusCode) -> StatusCode {
    set_last_error("AudioState resource or world not found");
    status
}

fn read<T>(operation: impl FnOnce(&AudioState) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    crate::read_audio(operation)
        .map_err(missing_resource)?
        .map_err(status_from_audio_error)
}

fn change<T>(operation: impl FnOnce(&mut AudioState) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    crate::write_audio(operation)
        .map_err(missing_resource)?
        .map_err(status_from_audio_error)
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
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            read(|audio| audio.modulator_handle(AudioVoiceId::from_raw(voice), slot as usize)).map(encode),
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
    acacia_ffi_abi::guard(|| {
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
            crate::device::mixer::change(|mixer| {
                mixer.set_modulator(AudioBusId::from_raw(bus), slot as usize, modulator)
            })
            .map(encode),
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
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            crate::device::mixer::read(|mixer| mixer.modulator_handle(AudioBusId::from_raw(bus), slot as usize))
                .map(encode),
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
    acacia_ffi_abi::guard(|| {
        let handle = match resolve(handle) {
            Ok(handle) => handle,
            Err(error) => return error,
        };
        let result = match handle.owner() {
            AudioModulatorOwner::Voice => read(|audio| audio.modulator(handle)),
            AudioModulatorOwner::Event => super::event::read(|events| events.modulator(handle)),
            AudioModulatorOwner::Bus => crate::device::mixer::read(|mixer| mixer.modulator(handle)),
        };
        value::write(out, result.map(|value| modulation::encode(Some(value))))
    })
}

/// Restarts or releases the installation behind a live handle.
fn control(handle: In<'_, FfiAudioModulatorHandle>, release: bool) -> StatusCode {
    let handle = match resolve(handle) {
        Ok(handle) => handle,
        Err(error) => return error,
    };
    match handle.owner() {
        AudioModulatorOwner::Bus => crate::device::mixer::change(|mixer| {
            if release {
                mixer.release_modulator(handle)
            } else {
                mixer.restart_modulator(handle)
            }
        }),
        AudioModulatorOwner::Voice => change(|audio| {
            if release {
                audio.release_modulator(handle)
            } else {
                audio.restart_modulator(handle)
            }
        }),
        AudioModulatorOwner::Event => super::event::change(|events| {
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
    acacia_ffi_abi::guard(|| control(handle, false))
}

/// Release AHDSR from its current level. Other kinds reject release. Preserves
/// transport; event controls affect current voices, not future starts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_modulator_release(handle: In<'_, FfiAudioModulatorHandle>) -> StatusCode {
    acacia_ffi_abi::guard(|| control(handle, true))
}
