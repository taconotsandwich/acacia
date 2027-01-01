use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_send(event: u32, target: u32, pre_fader: u8) -> f32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| {
            events.send_level(
                AudioEventId::from_raw(event),
                AudioBusId::from_raw(target),
                crate::device::routing::tap(pre_fader)?,
            )
        })
        .unwrap_or(f32::NAN)
    })
}
