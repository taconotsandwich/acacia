use super::mutate;
use crate::ffi_types::FfiAudioPlacement;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{self as abi, In};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_placement(id: u32, placement: In<'_, FfiAudioPlacement>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let placement = match abi::required(placement) {
            Ok(placement) => *placement,
            Err(err) => return report("placement", err),
        };
        match crate::device::placement::resolve(placement) {
            Ok(placement) => mutate(|events| events.set_placement(AudioEventId::from_raw(id), placement)),
            Err(status) => status,
        }
    })
}
