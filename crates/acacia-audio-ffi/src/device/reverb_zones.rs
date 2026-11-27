use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::conversions::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioReverbZone;
use crate::value;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_spatial::reverb_zone::invalid;
use acacia_audio_spatial::{reverb_zone::ReverbZone, reverb_zone::ReverbZoneId};
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, ffi::access::read_resource};

/// Adds `zone` and writes its ID to `id`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reverb_zone_create(
    zone: In<'_, FfiAudioReverbZone>,
    id: Out<'_, u64>,
) -> StatusCode {
    let zone = match abi::required(zone) {
        Ok(zone) => *zone,
        Err(err) => return report("zone", err),
    };
    if id.is_null() {
        return report("id", ArgError::Null { len: None });
    }
    with_audio_state_mut(|audio| {
        id.write(audio.add_reverb_zone(ReverbZone::from_ffi(zone)?)?.0);
        Ok(())
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reverb_zone_get(
    id: u64,
    zone: Out<'_, FfiAudioReverbZone>,
) -> StatusCode {
    if zone.is_null() {
        return report("zone", ArgError::Null { len: None });
    }
    value::write(
        zone,
        read_resource::<AudioState, _>(|audio| audio.reverb_zone(ReverbZoneId(id)))
            .and_then(|result| result.map_err(status_from_audio_error))
            .map(IntoFfi::into_ffi),
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reverb_zone_set(
    id: u64,
    zone: In<'_, FfiAudioReverbZone>,
) -> StatusCode {
    let zone = match abi::required(zone) {
        Ok(zone) => *zone,
        Err(err) => return report("zone", err),
    };
    with_audio_state_mut(|audio| {
        audio.set_reverb_zone(ReverbZoneId(id), ReverbZone::from_ffi(zone)?)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reverb_zone_remove(id: u64) -> StatusCode {
    with_audio_state_mut(|audio| audio.remove_reverb_zone(ReverbZoneId(id)))
}

/// Writes the zone count to `count`. With nonzero capacity, also writes every
/// zone ID to `ids`, refusing a capacity below the count.
///
/// # Safety
/// With nonzero `capacity`, `ids` points to that many writable IDs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_reverb_zone_list(
    ids: *mut u64,
    capacity: u32,
    count: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: the caller passes `ids` as writable for `capacity` IDs, or a
    // zero capacity, as this export's contract states.
    let ids = match unsafe { abi::out_slice(ids, capacity) } {
        Ok(ids) => ids,
        Err(err) => return report("ids", err),
    };
    if count.is_null() {
        return report("count", ArgError::Null { len: None });
    }
    let listed = read_resource::<AudioState, _>(|audio| {
        let zones: Vec<u64> = audio.reverb_zones().map(|(id, _)| id.0).collect();
        if !ids.is_empty() && !abi::copy_exact(ids, &zones).is_complete() {
            return Err(invalid("reverb zone list capacity is too small"));
        }
        Ok(zones.len() as u32)
    })
    .and_then(|result| result.map_err(status_from_audio_error));
    value::write(count, listed)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_reverb_level(voice: u32, level: f32) -> StatusCode {
    with_audio_state_mut(|audio| audio.set_reverb_level(VoiceId(voice), level))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_reverb_level(
    voice: u32,
    level: Out<'_, f32>,
) -> StatusCode {
    if level.is_null() {
        return report("level", ArgError::Null { len: None });
    }
    value::write(
        level,
        read_resource::<AudioState, _>(|audio| audio.voice_reverb_level(VoiceId(voice)))
            .and_then(|result| result.map_err(status_from_audio_error)),
    )
}
