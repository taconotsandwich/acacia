use acacia_audio_core::ffi::value;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub fn attached(
    entity: FfiEntity,
    dimension: u8,
) -> Result<acacia_audio_mixer::state::options::Placement, StatusCode> {
    use acacia_audio_device::state::internal::AudioStateInternal as _;
    use acacia_scripting_core::ffi::access::write_world;
    let entity = acacia_core::Entity::from(entity);
    write_world(|world| {
        if !world.is_alive(entity) {
            acacia_scripting_core::error_buffer::set_last_error("attached entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        #[cfg(feature = "dimension-3d")]
        if matches!(dimension, 0 | 3) {
            let pose = world
                .get_component::<acacia_ecs::GlobalTransform3D>(entity)
                .map(|transform| (transform.position, transform.rotation));
            if let Some((position, rotation)) = pose {
                world
                    .get_resource_mut::<acacia_audio_device::AudioState>()
                    .ok_or_else(|| value::invalid("audio state is unavailable"))?
                    .observe_source_pose(
                        acacia_audio_device::AudioSourceKey {
                            entity,
                            domain: acacia_audio_device::AudioSourceDomain::Source3D,
                        },
                        position,
                        rotation,
                    )
                    .map_err(super::status_from_audio_error)?;
                return Ok(acacia_audio_mixer::state::options::Placement::Attached3D(
                    entity,
                ));
            }
        }
        #[cfg(feature = "dimension-2d")]
        if matches!(dimension, 0 | 2) {
            let pose = world
                .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                .map(|transform| {
                    (
                        transform.position.extend(0.0),
                        glam::Quat::from_rotation_z(transform.rotation),
                    )
                });
            if let Some((position, rotation)) = pose {
                world
                    .get_resource_mut::<acacia_audio_device::AudioState>()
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
                return Ok(acacia_audio_mixer::state::options::Placement::Attached2D(
                    entity,
                ));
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

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_position3d(
    voice_id: u32,
    position: acacia_scripting_core::FfiVec3,
) -> StatusCode {
    super::voice::with_audio_state_mut(|state| {
        state.set_placement(
            acacia_audio_core::VoiceId(voice_id),
            acacia_audio_mixer::state::options::Placement::At3D(glam::Vec3::new(
                position.x, position.y, position.z,
            )),
        )
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_position2d(
    voice_id: u32,
    position: acacia_scripting_core::FfiVec2,
) -> StatusCode {
    super::voice::with_audio_state_mut(|state| {
        state.set_placement(
            acacia_audio_core::VoiceId(voice_id),
            acacia_audio_mixer::state::options::Placement::At2D(glam::Vec2::new(
                position.x, position.y,
            )),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_attach(
    voice_id: u32,
    entity: FfiEntity,
    dimension: u8,
) -> StatusCode {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        match attached(entity, dimension) {
            Ok(placement) => super::voice::with_audio_state_mut(|state| {
                state.set_placement(acacia_audio_core::VoiceId(voice_id), placement)
            }),
            Err(status) => status,
        }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (voice_id, entity, dimension);
        value::invalid("spatial audio is not enabled")
    }
}
