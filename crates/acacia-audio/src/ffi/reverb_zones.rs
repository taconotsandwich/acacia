use super::{status_from_audio_error, value, voice::with_audio_state_mut};
use crate::reverb_zone::invalid;
use crate::{AudioError, AudioState, BusId, ReverbZone, ReverbZoneBounds, ReverbZoneId, VoiceId};
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioReverbZone, StatusCode, ffi::access::read_resource};
use glam::{Quat, Vec3};

impl TryFrom<FfiAudioReverbZone> for ReverbZone {
    type Error = AudioError;
    fn try_from(value: FfiAudioReverbZone) -> Result<Self, Self::Error> {
        let center = Vec3::new(value.center_x, value.center_y, value.center_z);
        let bounds = match value.shape {
            0 => ReverbZoneBounds::Sphere {
                center,
                radius: value.size_x,
            },
            1 => ReverbZoneBounds::Box {
                center,
                half_extents: Vec3::new(value.size_x, value.size_y, value.size_z),
                rotation: Quat::from_xyzw(
                    value.rotation_x,
                    value.rotation_y,
                    value.rotation_z,
                    value.rotation_w,
                ),
            },
            _ => return Err(invalid("shape must be sphere (0) or box (1)")),
        };
        if value.enabled > 1 {
            return Err(invalid("enabled must be zero or one"));
        }
        let zone = Self {
            bounds,
            bus: BusId(value.bus),
            level: value.level,
            blend_distance: value.blend_distance,
            fade_seconds: value.fade_seconds,
            priority: value.priority,
            listener_mask: value.listener_mask,
            enabled: value.enabled != 0,
        };
        zone.validate()?;
        Ok(zone)
    }
}

impl From<ReverbZone> for FfiAudioReverbZone {
    fn from(value: ReverbZone) -> Self {
        let (shape, center, size, rotation) = match value.bounds {
            ReverbZoneBounds::Sphere { center, radius } => {
                (0, center, Vec3::new(radius, 0.0, 0.0), Quat::IDENTITY)
            }
            ReverbZoneBounds::Box {
                center,
                half_extents,
                rotation,
            } => (1, center, half_extents, rotation),
        };
        Self {
            center_x: center.x,
            center_y: center.y,
            center_z: center.z,
            size_x: size.x,
            size_y: size.y,
            size_z: size.z,
            rotation_x: rotation.x,
            rotation_y: rotation.y,
            rotation_z: rotation.z,
            rotation_w: rotation.w,
            bus: value.bus.0,
            level: value.level,
            blend_distance: value.blend_distance,
            fade_seconds: value.fade_seconds,
            priority: value.priority,
            listener_mask: value.listener_mask,
            enabled: u8::from(value.enabled),
            shape,
        }
    }
}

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
        id.write(audio.add_reverb_zone(ReverbZone::try_from(zone)?)?.0);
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
            .map(FfiAudioReverbZone::from),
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
        audio.set_reverb_zone(ReverbZoneId(id), ReverbZone::try_from(zone)?)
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
