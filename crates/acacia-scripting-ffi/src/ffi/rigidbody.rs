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
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiBVec3, FfiBodyType};
    use rapier3d::prelude::{ColliderBuilder, RigidBodyBuilder, Vector};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_physics::Rigidbody3D>("Rigidbody3D");
        world
    }

    fn setup_world_with_physics() -> World {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::PhysicsWorld::new());
        world
    }

    #[test]
    fn set_and_get_rigidbody_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let rb = FfiRigidbody3D {
            gravity_scale: 2.0,
            linear_damping: 0.5,
            angular_damping: 0.1,
            mass_override: 10.0,
            freeze_rotation: FfiBVec3 { x: 1, y: 0, z: 1 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::KINEMATIC,
            ccd_enabled: 1,
            has_mass_override: 1,
        };

        let status = unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.gravity_scale, 2.0);
        assert_eq!(out.linear_damping, 0.5);
        assert_eq!(out.angular_damping, 0.1);
        assert_eq!(out.mass_override, 10.0);
        assert_eq!(out.freeze_rotation.x, 1);
        assert_eq!(out.freeze_rotation.y, 0);
        assert_eq!(out.freeze_rotation.z, 1);
        assert_eq!(out.body_type, FfiBodyType::KINEMATIC);
        assert_eq!(out.ccd_enabled, 1);
        assert_eq!(out.has_mass_override, 1);

        clear_world_ptr();
    }

    #[test]
    fn rigidbody3d_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut rb = FfiRigidbody3D {
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };

        rb.body_type = FfiBodyType(255);
        assert_eq!(
            unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) },
            StatusCode::InvalidArgument
        );

        rb.body_type = FfiBodyType::DYNAMIC;
        rb.gravity_scale = f32::NAN;
        assert_eq!(
            unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) },
            StatusCode::InvalidArgument
        );

        rb.gravity_scale = 1.0;
        rb.has_mass_override = 1;
        rb.mass_override = 0.0;
        assert_eq!(
            unsafe { acacia_rigidbody3d_set(entity, &rb as *const FfiRigidbody3D) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn rigidbody3d_operations_reject_invalid_vectors_before_world_lookup() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let invalid_vec = FfiVec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };

        assert_eq!(
            unsafe { acacia_rigidbody3d_add_force(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_set_velocity(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_position(entity, &invalid_vec) },
            StatusCode::InvalidArgument
        );

        let zero_quat = FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_rotation(entity, &zero_quat) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn get_rigidbody_no_component_returns_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn get_rigidbody_null_out_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_rigidbody_null_in_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_mass_prefers_live_physics_body() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let body_handle = world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(e, RigidBodyBuilder::dynamic().build());
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_collider(
                e,
                ColliderBuilder::ball(1.0).density(2.0).build(),
                body_handle,
            );
        world.add_component(
            e,
            acacia_physics::Rigidbody3D {
                mass_override: Some(2.0),
                ..Default::default()
            },
        );

        let mass = unsafe { acacia_rigidbody3d_get_mass(entity) };
        assert!(mass > 2.0);

        clear_world_ptr();
    }

    #[test]
    fn center_of_mass_reads_live_physics_body() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let body_handle = world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(
                e,
                RigidBodyBuilder::dynamic()
                    .translation(Vector::new(2.0, 3.0, 4.0))
                    .build(),
            );
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_collider(e, ColliderBuilder::ball(1.0).build(), body_handle);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_rigidbody3d_get_center_of_mass(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((out.x, out.y, out.z), (2.0, 3.0, 4.0));

        clear_world_ptr();
    }

    #[test]
    fn sleep_and_wake_up_mutate_live_physics_body() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(e, RigidBodyBuilder::dynamic().can_sleep(true).build());

        let sleep_status = unsafe { acacia_rigidbody3d_sleep(entity) };
        assert_eq!(sleep_status, StatusCode::Ok);
        assert_eq!(unsafe { acacia_rigidbody3d_is_sleeping(entity) }, 1);

        let wake_status = unsafe { acacia_rigidbody3d_wake_up(entity) };
        assert_eq!(wake_status, StatusCode::Ok);
        assert_eq!(unsafe { acacia_rigidbody3d_is_sleeping(entity) }, 0);

        clear_world_ptr();
    }

    #[test]
    fn move_position_sets_kinematic_next_position() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(e, RigidBodyBuilder::kinematic_position_based().build());

        let target = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let status = unsafe { acacia_rigidbody3d_move_position(entity, &target) };
        assert_eq!(status, StatusCode::Ok);

        let next = world
            .resource::<acacia_physics::PhysicsWorld>()
            .get_body(e)
            .unwrap()
            .next_position()
            .translation;
        assert_eq!((next.x, next.y, next.z), (4.0, 5.0, 6.0));

        clear_world_ptr();
    }

    #[test]
    fn move_rotation_sets_kinematic_next_rotation() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(e, RigidBodyBuilder::kinematic_position_based().build());

        let target_quat = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let target = FfiQuat::from(target_quat);
        let status = unsafe { acacia_rigidbody3d_move_rotation(entity, &target) };
        assert_eq!(status, StatusCode::Ok);

        let next = world
            .resource::<acacia_physics::PhysicsWorld>()
            .get_body(e)
            .unwrap()
            .next_position()
            .rotation;
        assert!(
            (next.x - target_quat.x).abs() < 1e-5
                && (next.y - target_quat.y).abs() < 1e-5
                && (next.z - target_quat.z).abs() < 1e-5
                && (next.w - target_quat.w).abs() < 1e-5
        );

        clear_world_ptr();
    }

    #[test]
    fn move_position_and_rotation_preserve_same_step_target() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(e, RigidBodyBuilder::kinematic_position_based().build());

        let target_position = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let target_quat = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let target_rotation = FfiQuat::from(target_quat);
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_position(entity, &target_position) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_rotation(entity, &target_rotation) },
            StatusCode::Ok
        );

        let next = world
            .resource::<acacia_physics::PhysicsWorld>()
            .get_body(e)
            .unwrap()
            .next_position();
        assert_eq!(
            (next.translation.x, next.translation.y, next.translation.z),
            (4.0, 5.0, 6.0)
        );
        assert!(
            (next.rotation.x - target_quat.x).abs() < 1e-5
                && (next.rotation.y - target_quat.y).abs() < 1e-5
                && (next.rotation.z - target_quat.z).abs() < 1e-5
                && (next.rotation.w - target_quat.w).abs() < 1e-5
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_move_position_and_rotation_replay_preserves_same_step_target() {
        let mut world = setup_world_with_physics();
        set_world_ptr(&mut world as *mut World);
        acacia_scripting_core::script_commands::exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world
            .resource_mut::<acacia_physics::PhysicsWorld>()
            .insert_body(e, RigidBodyBuilder::kinematic_position_based().build());

        let target_position = FfiVec3 {
            x: 7.0,
            y: 8.0,
            z: 9.0,
        };
        let target_quat = glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let target_rotation = FfiQuat::from(target_quat);
        acacia_scripting_core::script_commands::enter_deferred();
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_position(entity, &target_position) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_rigidbody3d_move_rotation(entity, &target_rotation) },
            StatusCode::Ok
        );
        acacia_scripting_core::script_commands::exit_deferred();

        crate::domain_commands::flush_domain_commands(&mut world);
        let next = world
            .resource::<acacia_physics::PhysicsWorld>()
            .get_body(e)
            .unwrap()
            .next_position();
        assert_eq!(
            (next.translation.x, next.translation.y, next.translation.z),
            (7.0, 8.0, 9.0)
        );
        assert!(
            (next.rotation.x - target_quat.x).abs() < 1e-5
                && (next.rotation.y - target_quat.y).abs() < 1e-5
                && (next.rotation.z - target_quat.z).abs() < 1e-5
                && (next.rotation.w - target_quat.w).abs() < 1e-5
        );

        clear_world_ptr();
    }

    #[test]
    fn move_position_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_move_position(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn move_rotation_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_move_rotation(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_rigidbody_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_rigidbody_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut out = FfiRigidbody3D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        };
        let status =
            unsafe { acacia_rigidbody3d_get(FfiEntity(1), &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn add_force_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_force(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_impulse(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_torque_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_torque(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_torque_impulse_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_add_torque_impulse(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_null_force_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, std::ptr::null(), &point) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_null_point_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_null_impulse_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, std::ptr::null(), &point) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_null_point_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let impulse = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_non_finite_force_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let nan_force = FfiVec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &nan_force, &point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn add_force_at_point_non_finite_point_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let nan_point = FfiVec3 {
            x: f32::INFINITY,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &nan_point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn add_impulse_at_point_non_finite_impulse_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let nan_impulse = FfiVec3 {
            x: 0.0,
            y: f32::NAN,
            z: 0.0,
        };
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &nan_impulse, &point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn add_impulse_at_point_non_finite_point_returns_invalid_argument() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let impulse = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let nan_point = FfiVec3 {
            x: 0.0,
            y: f32::NAN,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &nan_point) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn add_force_at_point_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::ForceBuffer::default());
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) },
            StatusCode::EntityDead
        );

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::ForceBuffer::default());
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let impulse = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let point = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        assert_eq!(
            unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) },
            StatusCode::EntityDead
        );

        clear_world_ptr();
    }

    #[test]
    fn add_force_at_point_immediate_writes_to_buffer() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::ForceBuffer::default());
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) };
        assert_eq!(status, StatusCode::Ok);

        let buf = world.get_resource::<acacia_physics::ForceBuffer>().unwrap();
        assert_eq!(buf.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn add_impulse_at_point_immediate_writes_to_buffer() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::ForceBuffer::default());
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let impulse = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) };
        assert_eq!(status, StatusCode::Ok);

        let buf = world.get_resource::<acacia_physics::ForceBuffer>().unwrap();
        assert_eq!(buf.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn deferred_add_force_at_point_enqueues_command() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::ForceBuffer::default());
        set_world_ptr(&mut world as *mut World);
        acacia_scripting_core::script_commands::exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();

        let entity = acacia_entity_create();
        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };

        acacia_scripting_core::script_commands::enter_deferred();
        let status = unsafe { acacia_rigidbody3d_add_force_at_point(entity, &force, &point) };
        assert_eq!(status, StatusCode::Ok);
        acacia_scripting_core::script_commands::exit_deferred();

        // Nothing in the buffer yet.
        assert_eq!(
            world
                .get_resource::<acacia_physics::ForceBuffer>()
                .unwrap()
                .len(),
            0
        );

        crate::domain_commands::flush_domain_commands(&mut world);
        assert_eq!(
            world
                .get_resource::<acacia_physics::ForceBuffer>()
                .unwrap()
                .len(),
            1
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_add_impulse_at_point_enqueues_command() {
        let mut world = setup_world();
        world.insert_resource(acacia_physics::ForceBuffer::default());
        set_world_ptr(&mut world as *mut World);
        acacia_scripting_core::script_commands::exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();

        let entity = acacia_entity_create();
        let impulse = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let point = FfiVec3 {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        };

        acacia_scripting_core::script_commands::enter_deferred();
        let status = unsafe { acacia_rigidbody3d_add_impulse_at_point(entity, &impulse, &point) };
        assert_eq!(status, StatusCode::Ok);
        acacia_scripting_core::script_commands::exit_deferred();

        // Nothing in the buffer yet.
        assert_eq!(
            world
                .get_resource::<acacia_physics::ForceBuffer>()
                .unwrap()
                .len(),
            0
        );

        crate::domain_commands::flush_domain_commands(&mut world);
        assert_eq!(
            world
                .get_resource::<acacia_physics::ForceBuffer>()
                .unwrap()
                .len(),
            1
        );

        clear_world_ptr();
    }

    #[test]
    fn get_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_get_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set_velocity(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_angular_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status =
            unsafe { acacia_rigidbody3d_get_angular_velocity(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_angular_velocity_null_pointer_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_rigidbody3d_set_angular_velocity(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_force_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let force = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_rigidbody3d_add_force(entity, &force as *const FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_velocity_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_rigidbody3d_get_velocity(entity, &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_velocity_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let vel = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_rigidbody3d_set_velocity(entity, &vel as *const FfiVec3) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn add_force_no_world_returns_internal_error() {
        clear_world_ptr();
        let force = FfiVec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_add_force(FfiEntity(1), &force as *const FfiVec3) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_velocity_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status =
            unsafe { acacia_rigidbody3d_get_velocity(FfiEntity(1), &mut out as *mut FfiVec3) };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- Deferred read-through overlay (read-your-writes) ---

    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };

    fn reset_dispatch_state() {
        clear_world_ptr();
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn live_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
        FfiRigidbody3D {
            gravity_scale,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        }
    }

    fn get_rb(entity: FfiEntity) -> FfiRigidbody3D {
        let mut out = live_rigidbody(f32::NAN);
        let status = unsafe { acacia_rigidbody3d_get(entity, &mut out as *mut FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    /// Read-your-writes: in deferred mode, `acacia_rigidbody3d_set` then
    /// `acacia_rigidbody3d_get` returns the freshly written value within the same
    /// overlay scope, while the live world stays untouched.
    #[test]
    fn deferred_read_your_writes_gravity_scale() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            crate::conversions::rigidbody_from_ffi(live_rigidbody(1.0)).unwrap(),
        );

        enter_deferred();
        begin_script_overlay();

        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(9.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 9.0, "must read its own write");

        // Live component is untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<acacia_physics::Rigidbody3D>(e)
            .unwrap();
        assert_eq!(live.gravity_scale, 1.0, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Field merge: writing the rigidbody with only `gravity_scale` changed (all
    /// other fields carried from the live value) reads the new gravity_scale back
    /// while the untouched fields still match the live component.
    #[test]
    fn deferred_rigidbody_write_merges_over_live() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let mut base = live_rigidbody(1.0);
        base.linear_damping = 0.75;
        world.add_component(e, crate::conversions::rigidbody_from_ffi(base).unwrap());

        enter_deferred();
        begin_script_overlay();

        // Read live, change only gravity_scale, write back (mirrors a C# wrapper
        // doing `rb.gravityScale = 5.0`).
        let mut next = get_rb(entity);
        next.gravity_scale = 5.0;
        let status = unsafe { acacia_rigidbody3d_set(entity, &next as *const FfiRigidbody3D) };
        assert_eq!(status, StatusCode::Ok);

        let read = get_rb(entity);
        assert_eq!(read.gravity_scale, 5.0, "changed field must read through");
        assert_eq!(
            read.linear_damping, 0.75,
            "untouched field must still match live"
        );

        end_script_overlay();
        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending rigidbody write must NOT leak
    /// into script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_rigidbody_sees_snapshot() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            crate::conversions::rigidbody_from_ffi(live_rigidbody(1.0)).unwrap(),
        );

        enter_deferred();

        begin_script_overlay();
        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(42.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 42.0, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_rb(entity).gravity_scale,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = crate::domain_commands::take_domain_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred rigidbody write is NOT live during the
    /// dispatch scope, but after `flush_domain_commands` the live component
    /// reflects it (the next phase observes the write). The per-script overlay is
    /// also cleared once the scope ends, so no pending write survives the flush.
    #[test]
    fn deferred_rigidbody_write_becomes_live_after_flush() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(
            e,
            crate::conversions::rigidbody_from_ffi(live_rigidbody(1.0)).unwrap(),
        );

        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(9.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            acacia_scripting_core::script_commands::overlay_get_rigidbody(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        assert_eq!(
            world
                .get_component::<acacia_physics::Rigidbody3D>(e)
                .unwrap()
                .gravity_scale,
            1.0,
            "live world must not be mutated before flush"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        assert_eq!(
            world
                .get_component::<acacia_physics::Rigidbody3D>(e)
                .unwrap()
                .gravity_scale,
            9.0,
            "next phase must observe the flushed rigidbody write"
        );

        clear_world_ptr();
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or deferred command.
    #[test]
    fn non_deferred_rigidbody_writes_are_immediate() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        // Deferred is OFF (editor path).

        let status = unsafe {
            acacia_rigidbody3d_set(entity, &live_rigidbody(6.0) as *const FfiRigidbody3D)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(get_rb(entity).gravity_scale, 6.0);

        let live = world
            .get_component::<acacia_physics::Rigidbody3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(
            live.gravity_scale, 6.0,
            "live world reflects write immediately"
        );
        assert!(
            crate::domain_commands::take_domain_commands().is_empty(),
            "immediate path must not defer"
        );

        clear_world_ptr();
    }
}
