#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::mutate;
use crate::ffi::value;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::{AudioEventId, Placement};
use acacia_scripting_core::{FfiEntity, StatusCode};

#[cfg(feature = "dimension-3d")]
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

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_attach(
    id: u32,
    entity: FfiEntity,
    dimension: u8,
) -> StatusCode {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        use acacia_scripting_core::ffi::access::read_world;
        let entity = acacia_core::Entity::from(entity);
        let placement = read_world(|world| {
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
                return Ok(Placement::Attached3D(entity));
            }
            #[cfg(feature = "dimension-2d")]
            if matches!(dimension, 0 | 2)
                && world
                    .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                    .is_some()
            {
                return Ok(Placement::Attached2D(entity));
            }
            Err(value::invalid(
                "attached entity has no transform in the requested dimension",
            ))
        });
        match placement {
            Some(Ok(placement)) => {
                mutate(|events| events.set_placement(AudioEventId(id), placement))
            }
            Some(Err(status)) => status,
            None => super::missing_resource(StatusCode::InternalError),
        }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (id, entity, dimension);
        value::invalid("spatial audio is not enabled")
    }
}
