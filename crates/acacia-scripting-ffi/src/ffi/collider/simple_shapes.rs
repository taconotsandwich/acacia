use acacia_physics::Collider;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

use super::helpers::{
    defer_collider_kind, pending_collider_kind, COLLIDER_BOX_KEY, COLLIDER_CAPSULE_KEY,
    COLLIDER_CONE_KEY, COLLIDER_CYLINDER_KEY, COLLIDER_SPHERE_KEY,
};
use super::{
    FfiBoxCollider, FfiCapsuleCollider, FfiConeCollider, FfiCylinderCollider, FfiSphereCollider,
    COLLIDER_TYPE_BOX, COLLIDER_TYPE_CAPSULE, COLLIDER_TYPE_CONE, COLLIDER_TYPE_CYLINDER,
    COLLIDER_TYPE_SPHERE,
};

/// Copy the entity's `Collider::Box` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiBoxCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_box_collider_get(
    entity: FfiEntity,
    out: *mut FfiBoxCollider,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_BOX {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_BOX_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Box");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Box { half_extents }) => {
                unsafe {
                    *out = FfiBoxCollider {
                        half_extents: FfiVec3 {
                            x: half_extents.x,
                            y: half_extents.y,
                            z: half_extents.z,
                        },
                    }
                };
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
}

/// Replace the entity's `Collider` with `Collider::Box`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiBoxCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_box_collider_set(
    entity: FfiEntity,
    data: *const FfiBoxCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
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
                        Collider::Box {
                            half_extents: glam::Vec3::new(
                                ffi.half_extents.x,
                                ffi.half_extents.y,
                                ffi.half_extents.z,
                            ),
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
        let collider = Collider::Box {
            half_extents: glam::Vec3::new(
                ffi.half_extents.x,
                ffi.half_extents.y,
                ffi.half_extents.z,
            ),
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
}

/// Copy the entity's `Collider::Sphere` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiSphereCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_sphere_collider_get(
    entity: FfiEntity,
    out: *mut FfiSphereCollider,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_SPHERE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_SPHERE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Sphere");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Sphere { radius }) => {
                unsafe { *out = FfiSphereCollider { radius: *radius } };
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
}

/// Replace the entity's `Collider` with `Collider::Sphere`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiSphereCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_sphere_collider_set(
    entity: FfiEntity,
    data: *const FfiSphereCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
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
                    world.add_component(e, Collider::Sphere { radius: ffi.radius });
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
        let collider = Collider::Sphere { radius: ffi.radius };
        world.add_component(e, collider);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Copy the entity's `Collider::Capsule` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCapsuleCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_capsule_collider_get(
    entity: FfiEntity,
    out: *mut FfiCapsuleCollider,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_CAPSULE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CAPSULE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Capsule");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Capsule {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiCapsuleCollider {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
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
}

/// Replace the entity's `Collider` with `Collider::Capsule`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCapsuleCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_capsule_collider_set(
    entity: FfiEntity,
    data: *const FfiCapsuleCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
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
                        Collider::Capsule {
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
        let collider = Collider::Capsule {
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
}

/// Copy the entity's `Collider::Cylinder` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCylinderCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cylinder_collider_get(
    entity: FfiEntity,
    out: *mut FfiCylinderCollider,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_CYLINDER {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CYLINDER_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Cylinder");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Cylinder {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiCylinderCollider {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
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
}

/// Replace the entity's `Collider` with `Collider::Cylinder`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCylinderCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cylinder_collider_set(
    entity: FfiEntity,
    data: *const FfiCylinderCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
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
                        Collider::Cylinder {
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
        let collider = Collider::Cylinder {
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
}

/// Copy the entity's `Collider::Cone` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiConeCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cone_collider_get(
    entity: FfiEntity,
    out: *mut FfiConeCollider,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_CONE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CONE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Cone");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Cone {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiConeCollider {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Cone");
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
}

/// Replace the entity's `Collider` with `Collider::Cone`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiConeCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cone_collider_set(
    entity: FfiEntity,
    data: *const FfiConeCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_CONE);
            script_commands::overlay_record_value(e, COLLIDER_CONE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider::Cone {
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
        let collider = Collider::Cone {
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
}
