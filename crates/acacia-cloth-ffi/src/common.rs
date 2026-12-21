use core::fmt::Display;

use acacia_cloth::ClothData;
use acacia_core::Entity;
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

pub(super) const CLOTH_OVERLAY_KEY: &str = "acacia.cloth.data";
const MISSING_CLOTH: &str = "entity has no Cloth component";

pub(super) fn write_cloth<V, E>(
    entity: FfiEntity,
    check: impl FnOnce(&ClothData) -> Result<V, E>,
    apply: impl Fn(&mut ClothData, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Clone + Send + Sync + 'static,
    E: Display,
{
    checked_write::write_component::<ClothData, V, E>(
        Entity::from(entity),
        CLOTH_OVERLAY_KEY,
        MISSING_CLOTH,
        check,
        apply,
    )
}

pub(super) fn write_cloth_infallible<V>(
    entity: FfiEntity,
    value: V,
    apply: impl Fn(&mut ClothData, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Clone + Send + Sync + 'static,
{
    write_cloth(entity, |_| Ok::<_, &'static str>(value), apply)
}

pub(super) fn check_collider_alive(collider: FfiEntity) -> Result<Entity, StatusCode> {
    let collider = Entity::from(collider);
    match read_world(|world| world.is_alive(collider)) {
        Some(true) => Ok(collider),
        Some(false) => {
            set_last_error("collider entity is not alive");
            Err(StatusCode::EntityDead)
        }
        None => {
            set_last_error("no world pointer set");
            Err(StatusCode::InternalError)
        }
    }
}

pub(super) fn reject_error<E: Display>(error: E) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}
