use crate::ffi_types::FfiAudioPlacement;
use crate::value;
use acacia_audio_core::engine::RawId as _;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::state::options::AudioPlacement;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ffi_abi::{self as abi, In};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::options::{FfiAudioPlayOptions, PLAY_OPT_PLACEMENT};

pub const PLACEMENT_AT_2D: u8 = 1;
pub const PLACEMENT_AT_3D: u8 = 2;
pub const PLACEMENT_ATTACHED_2D: u8 = 3;
pub const PLACEMENT_ATTACHED_3D: u8 = 4;

impl Default for FfiAudioPlacement {
    fn default() -> Self {
        Self {
            entity: FfiEntity(0),
            x: 0.0,
            y: 0.0,
            z: 0.0,
            kind: 0,
            reserved0: 0,
            reserved1: 0,
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn resolve_attached(entity: FfiEntity, dimension: u8) -> Result<AudioPlacement, StatusCode> {
    use acacia_audio_device::state::internal::AudioStateInternal as _;
    use acacia_scripting_core::ffi::access::write_world;
    let entity = acacia_core::Entity::from(entity);
    write_world(|world| {
        if !world.is_alive(entity) {
            acacia_scripting_core::error_buffer::set_last_error("attached entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        #[cfg(feature = "dimension-3d")]
        if dimension == 3 {
            let pose = acacia_scripting_core::ffi::transform3d::world::world_transform_3d(world, entity)
                .map(|transform| (transform.position(), transform.rotation()));
            if let Some((position, rotation)) = pose {
                world
                    .get_resource_mut::<acacia_audio_device::Audio>()
                    .as_deref_mut()
                    .map(acacia_audio_device::AudioState::of_mut)
                    .ok_or_else(|| value::invalid("audio state is unavailable"))?
                    .observe_source_pose(
                        acacia_audio_device::AudioSourceKey {
                            entity,
                            domain: acacia_audio_device::AudioSourceDomain::Source3D,
                        },
                        position.to_glam(),
                        rotation.to_glam(),
                    )
                    .map_err(super::status_from_audio_error)?;
                return Ok(AudioPlacement::Attached3D(entity));
            }
        }
        #[cfg(feature = "dimension-2d")]
        if dimension == 2 {
            let pose =
                acacia_scripting_core::ffi::transform2d::world::world_transform_2d(world, entity).map(|transform| {
                    (
                        transform.position().to_glam().extend(0.0),
                        glam::Quat::from_rotation_z(transform.rotation()),
                    )
                });
            if let Some((position, rotation)) = pose {
                world
                    .get_resource_mut::<acacia_audio_device::Audio>()
                    .as_deref_mut()
                    .map(acacia_audio_device::AudioState::of_mut)
                    .ok_or_else(|| value::invalid("audio state is unavailable"))?
                    .observe_source_pose(
                        acacia_audio_device::AudioSourceKey {
                            entity,
                            domain: acacia_audio_device::AudioSourceDomain::Source2D,
                        },
                        position,
                        rotation,
                    )
                    .map_err(super::status_from_audio_error)?;
                return Ok(AudioPlacement::Attached2D(entity));
            }
        }
        Err(value::invalid(
            "attached entity has no transform in the requested dimension",
        ))
    })
    .unwrap_or_else(|| {
        acacia_scripting_core::error_buffer::set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn resolve(placement: FfiAudioPlacement) -> Result<AudioPlacement, StatusCode> {
    match placement.kind {
        #[cfg(feature = "dimension-2d")]
        PLACEMENT_AT_2D => {
            let position = glam::Vec2::new(placement.x, placement.y);
            if !position.is_finite() {
                return Err(value::invalid("audio placement position must be finite"));
            }
            Ok(AudioPlacement::At2D(position.to_script()))
        }
        #[cfg(feature = "dimension-3d")]
        PLACEMENT_AT_3D => {
            let position = glam::Vec3::new(placement.x, placement.y, placement.z);
            if !position.is_finite() {
                return Err(value::invalid("audio placement position must be finite"));
            }
            Ok(AudioPlacement::At3D(position.to_script()))
        }
        #[cfg(feature = "dimension-2d")]
        PLACEMENT_ATTACHED_2D => resolve_attached(placement.entity, 2),
        #[cfg(feature = "dimension-3d")]
        PLACEMENT_ATTACHED_3D => resolve_attached(placement.entity, 3),
        _ => Err(value::invalid("invalid or unsupported audio placement")),
    }
}

#[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
pub(crate) fn resolve(
    _placement: FfiAudioPlacement,
) -> Result<acacia_audio_mixer::state::options::AudioPlacement, StatusCode> {
    Err(value::invalid("spatial audio is not enabled"))
}

pub(crate) fn resolve_optional(
    options: In<'_, FfiAudioPlayOptions>,
) -> Result<Option<acacia_audio_mixer::state::options::AudioPlacement>, StatusCode> {
    let Some(&ffi) = options else {
        return Ok(None);
    };
    if ffi.flags & PLAY_OPT_PLACEMENT == 0 {
        return Ok(None);
    }
    resolve(ffi.placement).map(Some)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_placement(voice_id: u32, placement: In<'_, FfiAudioPlacement>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let placement = match abi::required(placement) {
            Ok(placement) => *placement,
            Err(err) => return report("placement", err),
        };
        match resolve(placement) {
            Ok(placement) => super::voice::with_audio_state_mut(|state| {
                state.set_placement(acacia_audio_core::AudioVoiceId::from_raw(voice_id), placement)
            }),
            Err(status) => status,
        }
    })
}
