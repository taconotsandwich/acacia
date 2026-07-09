use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

pub(super) fn with_cloth_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut acacia_cloth::ClothData) -> StatusCode,
{
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<acacia_cloth::ClothData>(e) {
            Some(cloth) => f(cloth),
            None => {
                set_last_error("entity has no Cloth component");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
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
