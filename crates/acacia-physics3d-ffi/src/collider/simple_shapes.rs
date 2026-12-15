use acacia_physics3d::Collider3D;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::helpers::{
    COLLIDER_BOX_KEY, COLLIDER_CAPSULE_KEY, COLLIDER_CONE_KEY, COLLIDER_CYLINDER_KEY, COLLIDER_SPHERE_KEY,
    defer_collider_kind, pending_collider_kind,
};
use crate::ffi_types::{FfiBoxCollider, FfiCapsuleCollider, FfiConeCollider, FfiCylinderCollider, FfiSphereCollider};

use super::{
    COLLIDER_TYPE_BOX, COLLIDER_TYPE_CAPSULE, COLLIDER_TYPE_CONE, COLLIDER_TYPE_CYLINDER, COLLIDER_TYPE_SPHERE,
};

/// Copy the entity's `Collider3D::Box` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_box_collider3d_get(entity: FfiEntity, out: Out<'_, FfiBoxCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_kind(e) {
                if kind == COLLIDER_TYPE_BOX
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_BOX_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Box");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider3D>(e).as_deref() {
                Some(Collider3D::Box { half_extents }) => {
                    out.write(FfiBoxCollider {
                        half_extents: *half_extents,
                    });
                    StatusCode::Ok
                }
                Some(_) => {
                    set_last_error("collider is not a Box");
                    StatusCode::ComponentNotFound
                }
                None => {
                    set_last_error("entity has no Collider");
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

/// Replace the entity's `Collider3D` with `Collider3D::Box`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_box_collider3d_set(entity: FfiEntity, data: In<'_, FfiBoxCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi = *data;
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                defer_collider_kind(e, COLLIDER_TYPE_BOX);
                script_commands::overlay_record_value(e, COLLIDER_BOX_KEY, ffi);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        world.add_component(
                            e,
                            Collider3D::Box {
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
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let collider = Collider3D::Box {
                half_extents: ffi.half_extents,
            };
            world.add_component(e, collider);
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

/// Copy the entity's `Collider3D::Sphere` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sphere_collider_get(entity: FfiEntity, out: Out<'_, FfiSphereCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_kind(e) {
                if kind == COLLIDER_TYPE_SPHERE
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_SPHERE_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Sphere");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider3D>(e).as_deref() {
                Some(Collider3D::Sphere { radius }) => {
                    out.write(FfiSphereCollider { radius: *radius });
                    StatusCode::Ok
                }
                Some(_) => {
                    set_last_error("collider is not a Sphere");
                    StatusCode::ComponentNotFound
                }
                None => {
                    set_last_error("entity has no Collider");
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

/// Replace the entity's `Collider3D` with `Collider3D::Sphere`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sphere_collider_set(entity: FfiEntity, data: In<'_, FfiSphereCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi = *data;
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                defer_collider_kind(e, COLLIDER_TYPE_SPHERE);
                script_commands::overlay_record_value(e, COLLIDER_SPHERE_KEY, ffi);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        world.add_component(e, Collider3D::Sphere { radius: ffi.radius });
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
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let collider = Collider3D::Sphere { radius: ffi.radius };
            world.add_component(e, collider);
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

/// Copy the entity's `Collider3D::Capsule` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_capsule_collider3d_get(entity: FfiEntity, out: Out<'_, FfiCapsuleCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_kind(e) {
                if kind == COLLIDER_TYPE_CAPSULE
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CAPSULE_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Capsule");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider3D>(e).as_deref() {
                Some(Collider3D::Capsule { half_height, radius }) => {
                    out.write(FfiCapsuleCollider {
                        half_height: *half_height,
                        radius: *radius,
                    });
                    StatusCode::Ok
                }
                Some(_) => {
                    set_last_error("collider is not a Capsule");
                    StatusCode::ComponentNotFound
                }
                None => {
                    set_last_error("entity has no Collider");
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

/// Replace the entity's `Collider3D` with `Collider3D::Capsule`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_capsule_collider3d_set(entity: FfiEntity, data: In<'_, FfiCapsuleCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi = *data;
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                defer_collider_kind(e, COLLIDER_TYPE_CAPSULE);
                script_commands::overlay_record_value(e, COLLIDER_CAPSULE_KEY, ffi);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        world.add_component(
                            e,
                            Collider3D::Capsule {
                                half_height: ffi.half_height,
                                radius: ffi.radius,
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
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let collider = Collider3D::Capsule {
                half_height: ffi.half_height,
                radius: ffi.radius,
            };
            world.add_component(e, collider);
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

/// Copy the entity's `Collider3D::Cylinder` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cylinder_collider_get(entity: FfiEntity, out: Out<'_, FfiCylinderCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_kind(e) {
                if kind == COLLIDER_TYPE_CYLINDER
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CYLINDER_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Cylinder");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider3D>(e).as_deref() {
                Some(Collider3D::Cylinder { half_height, radius }) => {
                    out.write(FfiCylinderCollider {
                        half_height: *half_height,
                        radius: *radius,
                    });
                    StatusCode::Ok
                }
                Some(_) => {
                    set_last_error("collider is not a Cylinder");
                    StatusCode::ComponentNotFound
                }
                None => {
                    set_last_error("entity has no Collider");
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

/// Replace the entity's `Collider3D` with `Collider3D::Cylinder`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cylinder_collider_set(entity: FfiEntity, data: In<'_, FfiCylinderCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi = *data;
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                defer_collider_kind(e, COLLIDER_TYPE_CYLINDER);
                script_commands::overlay_record_value(e, COLLIDER_CYLINDER_KEY, ffi);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        world.add_component(
                            e,
                            Collider3D::Cylinder {
                                half_height: ffi.half_height,
                                radius: ffi.radius,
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
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let collider = Collider3D::Cylinder {
                half_height: ffi.half_height,
                radius: ffi.radius,
            };
            world.add_component(e, collider);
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

#[path = "cone.rs"]
mod cone;
pub use cone::{acacia_cone_collider_get, acacia_cone_collider_set};
