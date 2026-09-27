use crate::AudioEventId;
use acacia_scripting_core::StatusCode;

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_count(event: u32) -> i32 {
    super::read(|events| events.effect_count(AudioEventId(event))).map_or(-1, |count| count as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_type(event: u32, slot: u32) -> i32 {
    super::read(|events| events.effect_kind(AudioEventId(event), slot as usize))
        .map_or(-1, |kind| kind as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_param(event: u32, slot: u32, index: u32) -> f32 {
    super::read(|events| events.effect_param(AudioEventId(event), slot as usize, index as usize))
        .unwrap_or(f32::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_effect_param(
    event: u32,
    slot: u32,
    index: u32,
    value: f32,
) -> StatusCode {
    super::mutate(|events| {
        events.set_effect_param(AudioEventId(event), slot as usize, index as usize, value)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_bypass(event: u32, slot: u32) -> u8 {
    super::read(|events| events.effect_bypass(AudioEventId(event), slot as usize))
        .map_or(255, u8::from)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_effect_bypass(
    event: u32,
    slot: u32,
    bypass: u8,
) -> StatusCode {
    if bypass > 1 {
        return crate::ffi::value::invalid("bypass must be 0 or 1");
    }
    super::mutate(|events| {
        events.set_effect_bypass(AudioEventId(event), slot as usize, bypass != 0)
    })
}
