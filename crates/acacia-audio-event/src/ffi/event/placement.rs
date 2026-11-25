#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::mutate;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_core::AudioEventId;
#[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
use acacia_audio_core::ffi::value;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::state::options::Placement;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_position3d(
    id: u32,
    position: acacia_scripting_core::FfiVec3,
) -> StatusCode {
    mutate(|events| {
        events.set_placement(
            AudioEventId(id),
            Placement::At3D(glam::Vec3::new(position.x, position.y, position.z)),
        )
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_position2d(
    id: u32,
    position: acacia_scripting_core::FfiVec2,
) -> StatusCode {
    mutate(|events| {
        events.set_placement(
            AudioEventId(id),
            Placement::At2D(glam::Vec2::new(position.x, position.y)),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_attach(
    id: u32,
    entity: FfiEntity,
    dimension: u8,
) -> StatusCode {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        match acacia_audio_device::ffi::placement::attached(entity, dimension) {
            Ok(placement) => mutate(|events| events.set_placement(AudioEventId(id), placement)),
            Err(status) => status,
        }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (id, entity, dimension);
        value::invalid("spatial audio is not enabled")
    }
}
