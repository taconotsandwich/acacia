use acacia_cloth::ClothData;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Run `f` against the installed world, or report that there is none.
fn in_world<F>(f: F) -> StatusCode
where
    F: FnOnce(&mut World) -> StatusCode,
{
    match with_world_mut(f) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn cloth_mut(world: &mut World, entity: Entity) -> Result<&mut ClothData, StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    match world.get_component_mut::<ClothData>(entity) {
        Some(cloth) => Ok(cloth),
        None => {
            set_last_error("entity has no Cloth component");
            Err(StatusCode::ComponentNotFound)
        }
    }
}

pub(super) fn with_cloth_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ClothData) -> StatusCode,
{
    in_world(|world| match cloth_mut(world, Entity::from(entity)) {
        Ok(cloth) => f(cloth),
        Err(status) => status,
    })
}

/// Like [`with_cloth_mut`], but refuses before touching the cloth when
/// `collider` does not name a live entity.
///
/// A reference to a dead entity resolves to nothing on every tick, so the
/// collider would silently never collide with anything. Refusing at the call
/// site is the only place a script can hear about it.
pub(super) fn with_cloth_and_collider_mut<F>(
    entity: FfiEntity,
    collider: FfiEntity,
    f: F,
) -> StatusCode
where
    F: FnOnce(&mut ClothData, Entity) -> StatusCode,
{
    in_world(|world| {
        let collider = Entity::from(collider);
        if !world.is_alive(collider) {
            set_last_error("collider entity is not alive");
            return StatusCode::EntityDead;
        }
        match cloth_mut(world, Entity::from(entity)) {
            Ok(cloth) => f(cloth, collider),
            Err(status) => status,
        }
    })
}

pub(super) fn require_unit_interval(name: &str, value: f32) -> bool {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        set_last_error(&format!("{name} must be finite and in range 0..1"));
        return false;
    }
    true
}

pub(super) fn require_non_negative(name: &str, value: f32) -> bool {
    if !value.is_finite() || value < 0.0 {
        set_last_error(&format!("{name} must be finite and >= 0"));
        return false;
    }
    true
}

pub(super) fn require_positive(name: &str, value: f32) -> bool {
    if !value.is_finite() || value <= 0.0 {
        set_last_error(&format!("{name} must be finite and > 0"));
        return false;
    }
    true
}

pub(super) fn require_finite_vec3(name: &str, x: f32, y: f32, z: f32) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        set_last_error(&format!("{name} must contain only finite values"));
        return false;
    }
    true
}
