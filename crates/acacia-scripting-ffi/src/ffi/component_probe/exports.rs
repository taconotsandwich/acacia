use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{
    managed_component_at, managed_component_category_exists, managed_component_count,
    managed_component_exists, managed_component_first,
};

/// Return `Ok` when the entity has the requested managed component wrapper.
///
/// This is intentionally a probe rather than a data getter. It lets C# wrapper
/// construction fail closed instead of fabricating a component object for an
/// entity that does not actually carry that native component.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_component_exists(entity: FfiEntity, kind: u32) -> StatusCode {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let exists = match managed_component_exists(world, e, kind) {
            Some(exists) => exists,
            None => {
                set_last_error("unknown managed component kind");
                return StatusCode::InvalidArgument;
            }
        };

        if exists {
            StatusCode::Ok
        } else {
            set_last_error("entity does not have requested managed component");
            StatusCode::ComponentNotFound
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return the first native managed-component wrapper kind on an entity within a category.
///
/// Category IDs are generated from managed component metadata:
/// 0 = Component, followed by generated base categories such as Renderer, Collider, and Joint.
///
/// # Safety
///
/// `out_kind` must be null or point to writable `u32` storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_component_first(
    entity: FfiEntity,
    category: u32,
    out_kind: *mut u32,
) -> StatusCode {
    if out_kind.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if !managed_component_category_exists(category) {
        set_last_error("unknown managed component category");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let Some(kind) = managed_component_first(world, e, category) else {
            set_last_error("entity does not have a component in requested category");
            return StatusCode::ComponentNotFound;
        };

        unsafe {
            *out_kind = kind;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Count native managed-component wrapper kinds on an entity within a category.
///
/// # Safety
///
/// `out_count` must be null or point to writable `u32` storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_component_count(
    entity: FfiEntity,
    category: u32,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if !managed_component_category_exists(category) {
        set_last_error("unknown managed component category");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let count = managed_component_count(world, e, category).unwrap_or_default();
        unsafe {
            *out_count = count;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return one native managed-component wrapper kind by category-local index.
///
/// # Safety
///
/// `out_kind` must be null or point to writable `u32` storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_component_at(
    entity: FfiEntity,
    category: u32,
    index: u32,
    out_kind: *mut u32,
) -> StatusCode {
    if out_kind.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if !managed_component_category_exists(category) {
        set_last_error("unknown managed component category");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let Some(kind) = managed_component_at(world, e, category, index) else {
            set_last_error("component category index is out of range");
            return StatusCode::ComponentNotFound;
        };

        unsafe {
            *out_kind = kind;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
