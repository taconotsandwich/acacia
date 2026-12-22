use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioEventId;
use acacia_scripting_core::StatusCode;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_send(event: u32, target: u32, level: f32, pre_fader: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::mutate(|events| {
            events.set_send(
                AudioEventId(event),
                AudioBusId(target),
                level,
                crate::device::routing::tap(pre_fader)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_send(event: u32, target: u32, pre_fader: u8) -> f32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| {
            events.send_level(
                AudioEventId(event),
                AudioBusId(target),
                crate::device::routing::tap(pre_fader)?,
            )
        })
        .unwrap_or(f32::NAN)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_remove_send(event: u32, target: u32, pre_fader: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::mutate(|events| {
            events.remove_send(
                AudioEventId(event),
                AudioBusId(target),
                crate::device::routing::tap(pre_fader)?,
            )
        })
    })
}
