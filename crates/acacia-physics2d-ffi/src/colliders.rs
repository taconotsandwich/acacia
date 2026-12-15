//! The circle and box collider entry points, plus the shared collider
//! discriminant and `ColliderProps2D` accessors. Capsule, polygon and edge
//! colliders live in [`super::extended_colliders`].

use acacia_core::Entity;
use acacia_physics2d::components::{Collider2D, ColliderProps2D};
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::ffi_types::{FfiBoxCollider2D, FfiCircleCollider2D, FfiColliderProps2D};

use super::types::{
    COLLIDER_2D_BOX_KEY, COLLIDER_2D_CIRCLE_KEY, COLLIDER_2D_PROPS_KEY, COLLIDER_2D_TYPE_BOX, COLLIDER_2D_TYPE_CAPSULE,
    COLLIDER_2D_TYPE_CIRCLE, COLLIDER_2D_TYPE_EDGE, COLLIDER_2D_TYPE_POLYGON, collider_props_from_ffi,
    collider_props_to_ffi, defer_collider_2d_kind, pending_collider_2d_kind,
};

// ---------------------------------------------------------------------------
// Collider2D + ColliderProps2D
// ---------------------------------------------------------------------------

/// Write the variant discriminant of the entity's `Collider2D` to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider2d_get_type(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_2d_kind(e) {
                out.write(kind);
                return StatusCode::Ok;
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Circle { .. }) => {
                    out.write(COLLIDER_2D_TYPE_CIRCLE);
                    StatusCode::Ok
                }
                Some(Collider2D::Box { .. }) => {
                    out.write(COLLIDER_2D_TYPE_BOX);
                    StatusCode::Ok
                }
                Some(Collider2D::Capsule { .. }) => {
                    out.write(COLLIDER_2D_TYPE_CAPSULE);
                    StatusCode::Ok
                }
                Some(Collider2D::Polygon { .. }) => {
                    out.write(COLLIDER_2D_TYPE_POLYGON);
                    StatusCode::Ok
                }
                Some(Collider2D::Edge { .. }) => {
                    out.write(COLLIDER_2D_TYPE_EDGE);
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
    })
}

/// Copy the entity's `ColliderProps2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider_props2d_get(entity: FfiEntity, out: Out<'_, FfiColliderProps2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(props) = script_commands::overlay_get_value(e, COLLIDER_2D_PROPS_KEY) {
                out.write(props);
                return StatusCode::Ok;
            }
            match world.get_component::<ColliderProps2D>(e) {
                Some(props) => {
                    out.write(collider_props_to_ffi(*props));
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
    })
}

/// Write the entity's `ColliderProps2D` (added if missing).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider_props2d_set(entity: FfiEntity, data: In<'_, FfiColliderProps2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let ffi = *data;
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
                        let prev = world.get_component::<ColliderProps2D>(e).map(|props| *props);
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
            // Preserve the existing PhysicsMaterial when the C# side writes via
            // the FFI (the FFI struct does not carry material data).
            let prev = world.get_component::<ColliderProps2D>(e).map(|props| *props);
            world.add_component(e, collider_props_from_ffi(ffi, prev));
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the entity's `Collider2D::Circle` data into `out`.
/// Returns `ComponentNotFound` if the collider is not a Circle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_circle_collider_get(entity: FfiEntity, out: Out<'_, FfiCircleCollider2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_2d_kind(e) {
                if kind == COLLIDER_2D_TYPE_CIRCLE
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_CIRCLE_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Circle");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Circle { radius }) => {
                    out.write(FfiCircleCollider2D { radius: *radius });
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
    })
}

/// Replace the entity's `Collider2D` with `Circle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_circle_collider_set(entity: FfiEntity, data: In<'_, FfiCircleCollider2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let ffi = *data;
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
    })
}

/// Read the entity's `Collider2D::Box` data into `out`.
/// Returns `ComponentNotFound` if the collider is not a Box.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_box_collider2d_get(entity: FfiEntity, out: Out<'_, FfiBoxCollider2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_2d_kind(e) {
                if kind == COLLIDER_2D_TYPE_BOX
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_BOX_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Box");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Box { half_extents }) => {
                    out.write(FfiBoxCollider2D {
                        half_extents: *half_extents,
                    });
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
    })
}

/// Replace the entity's `Collider2D` with `Box`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_box_collider2d_set(entity: FfiEntity, data: In<'_, FfiBoxCollider2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let ffi = *data;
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
                                half_extents: ffi.half_extents,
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
                    half_extents: ffi.half_extents,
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
    })
}
