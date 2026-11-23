use super::{change, read};
use acacia_audio_core::ffi::value;
use acacia_audio_device::ffi::modulation;
use acacia_audio_mixer::event::AudioEventId;
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::{FfiAudioModulator, FfiAudioModulatorHandle, StatusCode};

/// Configures the event's modulator in `slot` for current and future voices;
/// a null `modulator` clears it. Writes the new installation handle to `out`,
/// id zero when cleared. A null `out` is refused without mutation.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_modulator(
    event: u32,
    slot: u32,
    modulator: In<'_, FfiAudioModulator>,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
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
        change(|events| events.set_modulator(AudioEventId(event), slot as usize, modulator))
            .map(acacia_audio_mixer::ffi::modulator::encode),
    )
}

/// Writes the event's installation handle in `slot` to `out`. Id zero means
/// an empty slot.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_modulator(
    event: u32,
    slot: u32,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
    value::write(
        out,
        read(|events| events.modulator_handle(AudioEventId(event), slot as usize))
            .map(acacia_audio_mixer::ffi::modulator::encode),
    )
}
