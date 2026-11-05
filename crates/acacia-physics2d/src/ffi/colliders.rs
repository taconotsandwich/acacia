//! The circle and box collider entry points, plus the shared collider
//! discriminant and `ColliderProps2D` accessors. Capsule, polygon and edge
//! colliders live in [`super::extended_colliders`].

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::components::{Collider2D, ColliderProps2D};

use super::types::{
    COLLIDER_2D_BOX_KEY, COLLIDER_2D_CIRCLE_KEY, COLLIDER_2D_PROPS_KEY, COLLIDER_2D_TYPE_BOX,
    COLLIDER_2D_TYPE_CAPSULE, COLLIDER_2D_TYPE_CIRCLE, COLLIDER_2D_TYPE_EDGE,
    COLLIDER_2D_TYPE_POLYGON, FfiBoxCollider2D, FfiCircleCollider2D, FfiColliderProps2D,
    collider_props_from_ffi, collider_props_to_ffi, defer_collider_2d_kind,
    pending_collider_2d_kind, vec2_from_ffi, vec2_to_ffi,
};

// ---------------------------------------------------------------------------
// Collider2D + ColliderProps2D
// ---------------------------------------------------------------------------

/// Write the variant discriminant of the entity's `Collider2D` to `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider_2d_get_type(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            unsafe { *out = kind };
            return StatusCode::Ok;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Circle { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_CIRCLE };
                StatusCode::Ok
            }
            Some(Collider2D::Box { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_BOX };
                StatusCode::Ok
            }
            Some(Collider2D::Capsule { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_CAPSULE };
                StatusCode::Ok
            }
            Some(Collider2D::Polygon { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_POLYGON };
                StatusCode::Ok
            }
            Some(Collider2D::Edge { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_EDGE };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Copy the entity's `ColliderProps2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiColliderProps2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider_props_2d_get(
    entity: FfiEntity,
    out: *mut FfiColliderProps2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(props) = script_commands::overlay_get_value(e, COLLIDER_2D_PROPS_KEY) {
            unsafe { *out = props };
            return StatusCode::Ok;
        }
        match world.get_component::<ColliderProps2D>(e) {
            Some(props) => {
                unsafe { *out = collider_props_to_ffi(*props) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ColliderProps2D");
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

/// Write the entity's `ColliderProps2D` (added if missing).
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiColliderProps2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider_props_2d_set(
    entity: FfiEntity,
    data: *const FfiColliderProps2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, COLLIDER_2D_PROPS_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    let prev = world
                        .get_component::<ColliderProps2D>(e)
                        .map(|props| *props);
                    world.add_component(e, collider_props_from_ffi(ffi, prev));
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Preserve the existing PhysicsMaterial2D when the C# side writes via
        // the FFI (the FFI struct does not carry material data).
        let prev = world
            .get_component::<ColliderProps2D>(e)
            .map(|props| *props);
        world.add_component(e, collider_props_from_ffi(ffi, prev));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the entity's `Collider2D::Circle` data into `out`.
/// Returns `ComponentNotFound` if the collider is not a Circle.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCircleCollider2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_circle_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiCircleCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_CIRCLE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_CIRCLE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Circle");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Circle { radius }) => {
                unsafe { *out = FfiCircleCollider2D { radius: *radius } };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Circle");
                StatusCode::ComponentNotFound
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Circle`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCircleCollider2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_circle_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiCircleCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_CIRCLE);
            script_commands::overlay_record_value(e, COLLIDER_2D_CIRCLE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider2D::Circle { radius: ffi.radius });
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Collider2D::Circle { radius: ffi.radius });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the entity's `Collider2D::Box` data into `out`.
/// Returns `ComponentNotFound` if the collider is not a Box.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiBoxCollider2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_box_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiBoxCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_BOX {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_BOX_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Box");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider2D>(e).as_deref() {
            Some(Collider2D::Box { half_extents }) => {
                unsafe {
                    *out = FfiBoxCollider2D {
                        half_extents: vec2_to_ffi(*half_extents),
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Box");
                StatusCode::ComponentNotFound
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Box`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiBoxCollider2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_box_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiBoxCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_BOX);
            script_commands::overlay_record_value(e, COLLIDER_2D_BOX_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider2D::Box {
                            half_extents: vec2_from_ffi(ffi.half_extents),
                        },
                    );
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(
            e,
            Collider2D::Box {
                half_extents: vec2_from_ffi(ffi.half_extents),
            },
        );
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
