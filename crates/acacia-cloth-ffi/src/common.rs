use acacia_cloth::ClothData;
use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_component_mut_or_report, write_world_status};
use acacia_scripting_core::ffi::validation;
use acacia_scripting_core::{FfiEntity, StatusCode};

pub(super) fn with_cloth_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ClothData) -> StatusCode,
{
    with_component_mut_or_report::<ClothData>(entity, "entity has no Cloth component", f)
}

/// Like [`with_cloth_mut`], but refuses before touching the cloth when
/// `collider` does not name a live entity.
///
/// A reference to a dead entity resolves to nothing on every tick, so the
/// collider would silently never collide with anything. Refusing at the call
/// site is the only place a script can hear about it.
pub(super) fn with_cloth_and_collider_mut<F>(entity: FfiEntity, collider: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ClothData, Entity) -> StatusCode,
{
    write_world_status(|world| {
        let collider = Entity::from(collider);
        if !world.is_alive(collider) {
            set_last_error("collider entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let entity = Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let Some(cloth) = world.get_component_mut::<ClothData>(entity) else {
            set_last_error("entity has no Cloth component");
            return Err(StatusCode::ComponentNotFound);
        };
        Ok(f(cloth, collider))
    })
    .unwrap_or_else(|status| status)
}

pub(super) fn require_unit_interval(name: &str, value: f32) -> bool {
    validation::require_unit(value, name).is_ok()
}

pub(super) fn require_non_negative(name: &str, value: f32) -> bool {
    validation::require_non_negative(value, name).is_ok()
}

pub(super) fn require_positive(name: &str, value: f32) -> bool {
    validation::require_positive(value, name).is_ok()
}

pub(super) fn require_finite_vec3(name: &str, x: f32, y: f32, z: f32) -> bool {
    validation::require_finite_vec3(glam::Vec3::new(x, y, z), name).is_ok()
}
