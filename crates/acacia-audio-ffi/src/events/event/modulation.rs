use super::{change, read};
use crate::device::modulation;
use crate::ffi_types::{FfiAudioModulator, FfiAudioModulatorHandle};
use crate::value;
use acacia_audio_core::AudioEventId;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{In, Out};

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
            change(|events| events.set_modulator(AudioEventId(event), slot as usize, modulator))
                .map(crate::conversions::modulator::encode),
        )
    })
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
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            read(|events| events.modulator_handle(AudioEventId(event), slot as usize))
                .map(crate::conversions::modulator::encode),
        )
    })
}
