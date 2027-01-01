use super::read;
use crate::ffi_types::FfiAudioModulatorHandle;
use crate::value;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;

/// Writes the event's installation handle in `slot` to `out`. Id zero means
/// an empty slot.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_modulator(
    event: u32,
    slot: u32,
    out: Out<'_, FfiAudioModulatorHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            read(|events| events.modulator_handle(AudioEventId::from_raw(event), slot as usize))
                .map(crate::conversions::modulator::encode),
        )
    })
}
