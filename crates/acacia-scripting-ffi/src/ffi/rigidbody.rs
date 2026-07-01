use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiRigidbody3D, FfiVec3};

fn invalid_rigidbody<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn vec3_from_ffi_checked(value: FfiVec3, name: &str) -> Result<glam::Vec3, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() || !value.z.is_finite() {
        return invalid_rigidbody(&format!("{name} must contain only finite values"));
    }
    Ok(glam::Vec3::new(value.x, value.y, value.z))
}

fn quat_from_ffi_checked(value: FfiQuat, name: &str) -> Result<glam::Quat, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() || !value.z.is_finite() || !value.w.is_finite()
    {
        return invalid_rigidbody(&format!("{name} must contain only finite values"));
    }
    let length_squared =
        value.x * value.x + value.y * value.y + value.z * value.z + value.w * value.w;
    if !length_squared.is_finite() || length_squared <= 0.0 {
        return invalid_rigidbody(&format!("{name} must not be the zero quaternion"));
    }
    Ok(glam::Quat::from_xyzw(value.x, value.y, value.z, value.w))
}

/// Copy the entity's `Rigidbody3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiRigidbody3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_get(
    entity: FfiEntity,
    out: *mut FfiRigidbody3D,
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
        match world.get_component::<acacia_physics::Rigidbody3D>(e) {
            Some(rb) => {
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending whole-rigidbody write so it observes its
                // own writes within the same callback.
                let ffi_rb = if acacia_scripting_core::script_commands::is_deferred() {
                    acacia_scripting_core::script_commands::overlay_get_rigidbody(e)
                        .unwrap_or_else(|| crate::conversions::rigidbody_to_ffi(*rb))
                } else {
                    crate::conversions::rigidbody_to_ffi(*rb)
                };
                unsafe { *out = ffi_rb };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Rigidbody3D");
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

/// Overwrite the entity's `Rigidbody3D` with the value at `data`.
/// If the entity does not have a `Rigidbody3D`, one is added.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiRigidbody3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_set(
    entity: FfiEntity,
    data: *const FfiRigidbody3D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_rb = unsafe { *data };
    let rb = match crate::conversions::rigidbody_from_ffi(ffi_rb) {
        Ok(rb) => rb,
        Err(status) => return status,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_rigidbody(e, ffi_rb);
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::SetRigidbody3D {
                entity: e,
                data: ffi_rb,
            },
        );
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            if pw.lookup_body(e).is_some() {
                pw.remove_body(e);
            }
        }
        world.add_component(e, rb);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Apply a continuous force to the rigidbody.
///
/// # Safety
///
/// `force` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_add_force(
    entity: FfiEntity,
    force: *const FfiVec3,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f_ffi = unsafe { *force };
    let f = match vec3_from_ffi_checked(f_ffi, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::AddForce {
                entity: acacia_core::Entity::from(entity),
                force: [f_ffi.x, f_ffi.y, f_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::ForceBuffer>() {
            Some(buf) => {
                buf.add_force(e, f);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
                StatusCode::InternalError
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

/// Apply an instant impulse to the rigidbody.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_add_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec3,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i_ffi = unsafe { *impulse };
    let i = match vec3_from_ffi_checked(i_ffi, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::AddImpulse {
                entity: acacia_core::Entity::from(entity),
                impulse: [i_ffi.x, i_ffi.y, i_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::ForceBuffer>() {
            Some(buf) => {
                buf.add_impulse(e, i);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
                StatusCode::InternalError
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

/// Apply a continuous torque to the rigidbody.
///
/// # Safety
///
/// `torque` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_add_torque(
    entity: FfiEntity,
    torque: *const FfiVec3,
) -> StatusCode {
    if torque.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let t_ffi = unsafe { *torque };
    let t = match vec3_from_ffi_checked(t_ffi, "torque") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::AddTorque {
                entity: acacia_core::Entity::from(entity),
                torque: [t_ffi.x, t_ffi.y, t_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::ForceBuffer>() {
            Some(buf) => {
                buf.add_torque(e, t);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
                StatusCode::InternalError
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

/// Apply an instant torque impulse to the rigidbody.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_add_torque_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec3,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i_ffi = unsafe { *impulse };
    let i = match vec3_from_ffi_checked(i_ffi, "torque impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::AddTorqueImpulse {
                entity: acacia_core::Entity::from(entity),
                impulse: [i_ffi.x, i_ffi.y, i_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::ForceBuffer>() {
            Some(buf) => {
                buf.add_torque_impulse(e, i);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
                StatusCode::InternalError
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

/// Apply a continuous force at a world-space point on the rigidbody.
///
/// # Safety
///
/// `force` and `point` must each point to a valid, readable `FfiVec3`. Neither
/// may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_add_force_at_point(
    entity: FfiEntity,
    force: *const FfiVec3,
    point: *const FfiVec3,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f_ffi = unsafe { *force };
    let p_ffi = unsafe { *point };
    let f = match vec3_from_ffi_checked(f_ffi, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p = match vec3_from_ffi_checked(p_ffi, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::AddForceAtPoint {
                entity: acacia_core::Entity::from(entity),
                force: [f_ffi.x, f_ffi.y, f_ffi.z],
                point: [p_ffi.x, p_ffi.y, p_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::ForceBuffer>() {
            Some(buf) => {
                buf.add_force_at_point(e, f, p);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
                StatusCode::InternalError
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

/// Apply an instant impulse at a world-space point on the rigidbody.
///
/// # Safety
///
/// `impulse` and `point` must each point to a valid, readable `FfiVec3`.
/// Neither may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_add_impulse_at_point(
    entity: FfiEntity,
    impulse: *const FfiVec3,
    point: *const FfiVec3,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i_ffi = unsafe { *impulse };
    let p_ffi = unsafe { *point };
    let i = match vec3_from_ffi_checked(i_ffi, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p = match vec3_from_ffi_checked(p_ffi, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::AddImpulseAtPoint {
                entity: acacia_core::Entity::from(entity),
                impulse: [i_ffi.x, i_ffi.y, i_ffi.z],
                point: [p_ffi.x, p_ffi.y, p_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::ForceBuffer>() {
            Some(buf) => {
                buf.add_impulse_at_point(e, i, p);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
                StatusCode::InternalError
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

/// Read the linear velocity of the rigidbody.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_get_velocity(
    entity: FfiEntity,
    out: *mut FfiVec3,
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
        match world.get_resource::<acacia_physics::PhysicsWorld>() {
            Some(pw) => match pw.get_velocity(e) {
                Some(v) => {
                    unsafe { *out = FfiVec3::from(v) };
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no physics body");
                    StatusCode::ComponentNotFound
                }
            },
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Set the linear velocity of the rigidbody.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_set_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec3,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v_ffi = unsafe { *velocity };
    let v = match vec3_from_ffi_checked(v_ffi, "velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::SetVelocity {
                entity: acacia_core::Entity::from(entity),
                velocity: [v_ffi.x, v_ffi.y, v_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            Some(pw) => {
                pw.set_velocity(e, v);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Read the angular velocity of the rigidbody.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_get_angular_velocity(
    entity: FfiEntity,
    out: *mut FfiVec3,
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
        match world.get_resource::<acacia_physics::PhysicsWorld>() {
            Some(pw) => match pw.get_angular_velocity(e) {
                Some(v) => {
                    unsafe { *out = FfiVec3::from(v) };
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no physics body");
                    StatusCode::ComponentNotFound
                }
            },
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Set the angular velocity of the rigidbody.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_set_angular_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec3,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v_ffi = unsafe { *velocity };
    let v = match vec3_from_ffi_checked(v_ffi, "angular velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::SetAngularVelocity {
                entity: acacia_core::Entity::from(entity),
                velocity: [v_ffi.x, v_ffi.y, v_ffi.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            Some(pw) => {
                pw.set_angular_velocity(e, v);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Move a kinematic rigidbody to a target position on the next physics step.
///
/// # Safety
///
/// `target` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_move_position(
    entity: FfiEntity,
    target: *const FfiVec3,
) -> StatusCode {
    if target.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let target = unsafe { *target };
    let target_vec = match vec3_from_ffi_checked(target, "target position") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::MovePosition {
                entity: acacia_core::Entity::from(entity),
                target: [target.x, target.y, target.z],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            Some(pw) => {
                if pw.lookup_body(e).is_none() {
                    set_last_error("entity has no physics body");
                    return StatusCode::ComponentNotFound;
                }
                pw.move_position(e, target_vec);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Rotate a kinematic rigidbody to a target rotation on the next physics step.
///
/// # Safety
///
/// `target` must point to a valid, readable `FfiQuat`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_move_rotation(
    entity: FfiEntity,
    target: *const FfiQuat,
) -> StatusCode {
    if target.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let target = unsafe { *target };
    let target_quat = match quat_from_ffi_checked(target, "target rotation") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics3dCommand::MoveRotation {
                entity: acacia_core::Entity::from(entity),
                target: [target.x, target.y, target.z, target.w],
            },
        );
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            Some(pw) => {
                if pw.lookup_body(e).is_none() {
                    set_last_error("entity has no physics body");
                    return StatusCode::ComponentNotFound;
                }
                pw.move_rotation(e, target_quat);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Get the mass of the rigidbody. Returns `mass_override` if set, else 1.0
/// (Rapier's default mass for a unit-density body).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_get_mass(entity: FfiEntity) -> f32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0.0;
        }
        if let Some(mass) = world
            .get_resource::<acacia_physics::PhysicsWorld>()
            .and_then(|pw| pw.get_mass(e))
        {
            return mass;
        }
        world
            .get_component::<acacia_physics::Rigidbody3D>(e)
            .map(|rb| rb.mass_override.unwrap_or(1.0))
            .unwrap_or(0.0)
    })
    .unwrap_or(0.0)
}

/// Read the center of mass for the rigidbody.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_get_center_of_mass(
    entity: FfiEntity,
    out: *mut FfiVec3,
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
        if let Some(center) = world
            .get_resource::<acacia_physics::PhysicsWorld>()
            .and_then(|pw| pw.center_of_mass(e))
        {
            unsafe { *out = FfiVec3::from(center) };
            return StatusCode::Ok;
        }
        if let Some(t) = world.get_component::<acacia_ecs::transform3d::LocalTransform3D>(e) {
            unsafe {
                *out = FfiVec3 {
                    x: t.position.x,
                    y: t.position.y,
                    z: t.position.z,
                }
            };
        } else {
            unsafe {
                *out = FfiVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                }
            };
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

/// Query whether the rigidbody is sleeping.
///
/// Returns 1 if sleeping, 0 if awake or if no physics body exists.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_is_sleeping(entity: FfiEntity) -> u8 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0;
        }
        world
            .get_resource::<acacia_physics::PhysicsWorld>()
            .and_then(|pw| pw.is_sleeping(e))
            .map(u8::from)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// Wake the rigidbody from sleep.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_wake_up(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            Some(pw) => {
                if pw.lookup_body(e).is_none() {
                    set_last_error("entity has no physics body");
                    return StatusCode::ComponentNotFound;
                }
                pw.wake_up(e);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

/// Put the rigidbody to sleep.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody3d_sleep(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
            Some(pw) => {
                if pw.lookup_body(e).is_none() {
                    set_last_error("entity has no physics body");
                    return StatusCode::ComponentNotFound;
                }
                pw.sleep(e);
                StatusCode::Ok
            }
            None => {
                set_last_error("PhysicsWorld resource not found");
                StatusCode::InternalError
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

#[cfg(test)]
#[path = "rigidbody/tests.rs"]
mod tests;
