use super::value;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) fn attached(entity: FfiEntity, dimension: u8) -> Result<crate::Placement, StatusCode> {
    use acacia_scripting_core::ffi::access::read_world;
    let entity = acacia_core::Entity::from(entity);
    read_world(|world| {
        if !world.is_alive(entity) {
            acacia_scripting_core::error_buffer::set_last_error("attached entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        #[cfg(feature = "dimension-3d")]
        if matches!(dimension, 0 | 3)
            && world
                .get_component::<acacia_ecs::GlobalTransform3D>(entity)
                .is_some()
        {
            return Ok(crate::Placement::Attached3D(entity));
        }
        #[cfg(feature = "dimension-2d")]
        if matches!(dimension, 0 | 2)
            && world
                .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                .is_some()
        {
            return Ok(crate::Placement::Attached2D(entity));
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_position3d(
    voice_id: u32,
    position: acacia_scripting_core::FfiVec3,
) -> StatusCode {
    super::voice::with_audio_state_mut(|state| {
        state.set_placement(
            crate::VoiceId(voice_id),
            crate::Placement::At3D(glam::Vec3::new(position.x, position.y, position.z)),
        )
    })
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_position2d(
    voice_id: u32,
    position: acacia_scripting_core::FfiVec2,
) -> StatusCode {
    super::voice::with_audio_state_mut(|state| {
        state.set_placement(
            crate::VoiceId(voice_id),
            crate::Placement::At2D(glam::Vec2::new(position.x, position.y)),
        )
    })
}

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
                state.set_placement(crate::VoiceId(voice_id), placement)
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
