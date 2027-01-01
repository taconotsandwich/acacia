//! `Joint3D` exports. A script reads and writes the joint of an entity that
//! has one; a deferred write lands in the overlay at once and in the world
//! when the dispatch ends. Only the physics step breaks a joint, so a write
//! keeps the joint's `broken` state.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector3};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics3d::{Joint3D, JointKind3D, JointMotor};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::validation::{
    bool_from_u8, invalid_arg, require_finite, require_finite_vec3, require_non_negative, require_non_zero_vec3,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec3;

use crate::ffi_types::{FfiJoint3D, FfiJointKind3D};
use crate::overlays::{overlay_observe_joint, overlay_record_joint, overlay_record_joint_removed};

const MISSING_JOINT: &str = "entity has no Joint3D";

/// Every writable `Joint3D` field, validated.
#[derive(Clone)]
struct JointWrite {
    body_a: Entity,
    body_b: Entity,
    kind: JointKind3D,
    anchor_a: Vec3,
    anchor_b: Vec3,
    break_force: Option<f32>,
    break_torque: Option<f32>,
    enable_collision: bool,
}

fn apply_joint(joint: &mut Joint3D, write: JointWrite) {
    joint.set_body_a(write.body_a);
    joint.set_body_b(write.body_b);
    joint.set_kind(write.kind);
    joint.set_anchor_a(write.anchor_a);
    joint.set_anchor_b(write.anchor_b);
    joint.set_break_force(write.break_force);
    joint.set_break_torque(write.break_torque);
    joint.set_enable_collision(write.enable_collision);
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn missing_joint() -> StatusCode {
    set_last_error(MISSING_JOINT);
    StatusCode::ComponentNotFound
}

/// Run `read` on the entity's `Joint3D` as the script sees it.
fn read_joint<T, F: FnOnce(&Joint3D) -> T>(entity: Entity, read: F) -> Result<T, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let live = |read: F| {
            let joint = world.get_component::<Joint3D>(entity).ok_or_else(missing_joint)?;
            Ok(read(&joint))
        };
        if !script_commands::is_deferred() {
            return live(read);
        }
        overlay_observe_joint(entity, |pending| match pending {
            Some(joint) => joint.map(read).ok_or_else(missing_joint),
            None => live(read),
        })
    })
    .unwrap_or_else(|| Err(no_world()))
}

fn limits(has: u8, min: f32, max: f32, name: &str) -> Result<Option<(f32, f32)>, StatusCode> {
    if !bool_from_u8(has, &format!("{name} flag"))? {
        return Ok(None);
    }
    let min = require_finite(min, name)?;
    let max = require_finite(max, name)?;
    if min > max {
        return invalid_arg(&format!("{name} minimum must not exceed the maximum"));
    }
    Ok(Some((min, max)))
}

fn motor(ffi: &FfiJoint3D) -> Result<Option<JointMotor>, StatusCode> {
    if !bool_from_u8(ffi.has_motor, "joint motor flag")? {
        return Ok(None);
    }
    Ok(Some(JointMotor {
        target_velocity: require_finite(ffi.motor_target_velocity, "joint motor target velocity")?,
        target_position: require_finite(ffi.motor_target_position, "joint motor target position")?,
        stiffness: require_non_negative(ffi.motor_stiffness, "joint motor stiffness")?,
        damping: require_non_negative(ffi.motor_damping, "joint motor damping")?,
        max_force: require_non_negative(ffi.motor_max_force, "joint motor max force")?,
    }))
}

fn break_limit(has: u8, value: f32, name: &str) -> Result<Option<f32>, StatusCode> {
    if bool_from_u8(has, &format!("{name} flag"))? {
        require_non_negative(value, name).map(Some)
    } else {
        Ok(None)
    }
}

fn kind_from_ffi(ffi: &FfiJoint3D) -> Result<JointKind3D, StatusCode> {
    let kind = ffi.kind;
    if kind == FfiJointKind3D::FIXED {
        Ok(JointKind3D::Fixed)
    } else if kind == FfiJointKind3D::REVOLUTE {
        Ok(JointKind3D::Revolute {
            axis: require_non_zero_vec3(ffi.axis.to_glam(), "revolute joint axis")?,
            limits: limits(ffi.has_limits, ffi.min_limit, ffi.max_limit, "revolute joint limits")?,
            motor: motor(ffi)?,
        })
    } else if kind == FfiJointKind3D::PRISMATIC {
        Ok(JointKind3D::Prismatic {
            axis: require_non_zero_vec3(ffi.axis.to_glam(), "prismatic joint axis")?,
            limits: limits(ffi.has_limits, ffi.min_limit, ffi.max_limit, "prismatic joint limits")?,
            motor: motor(ffi)?,
        })
    } else if kind == FfiJointKind3D::SPHERICAL {
        let swing_limit = if bool_from_u8(ffi.has_limits, "spherical joint swing limit flag")? {
            Some(require_non_negative(ffi.max_limit, "spherical joint swing limit")?)
        } else {
            None
        };
        Ok(JointKind3D::Spherical {
            swing_limit,
            twist_limits: limits(
                ffi.has_twist_limits,
                ffi.twist_min,
                ffi.twist_max,
                "spherical joint twist limits",
            )?,
        })
    } else if kind == FfiJointKind3D::ROPE {
        let min_distance = require_non_negative(ffi.min_limit, "rope joint minimum distance")?;
        let max_distance = require_non_negative(ffi.max_limit, "rope joint maximum distance")?;
        if min_distance > max_distance {
            return invalid_arg("rope joint minimum distance must not exceed the maximum");
        }
        Ok(JointKind3D::Rope {
            min_distance,
            max_distance,
        })
    } else if kind == FfiJointKind3D::SPRING {
        Ok(JointKind3D::Spring {
            rest_length: require_non_negative(ffi.rest_length, "spring joint rest length")?,
            stiffness: require_non_negative(ffi.stiffness, "spring joint stiffness")?,
            damping: require_non_negative(ffi.damping, "spring joint damping")?,
        })
    } else {
        invalid_arg("joint kind is not a JointKind3D")
    }
}

fn joint_from_ffi(ffi: &FfiJoint3D) -> Result<JointWrite, StatusCode> {
    Ok(JointWrite {
        body_a: Entity::from(FfiEntity(ffi.body_a)),
        body_b: Entity::from(FfiEntity(ffi.body_b)),
        kind: kind_from_ffi(ffi)?,
        anchor_a: require_finite_vec3(ffi.anchor_a.to_glam(), "joint anchor a")?,
        anchor_b: require_finite_vec3(ffi.anchor_b.to_glam(), "joint anchor b")?,
        break_force: break_limit(ffi.has_break_force, ffi.break_force, "joint break force")?,
        break_torque: break_limit(ffi.has_break_torque, ffi.break_torque, "joint break torque")?,
        enable_collision: bool_from_u8(ffi.enable_collision, "joint enable_collision")?,
    })
}

fn write_limits(ffi: &mut FfiJoint3D, limits: Option<(f32, f32)>) {
    if let Some((min, max)) = limits {
        ffi.has_limits = 1;
        ffi.min_limit = min;
        ffi.max_limit = max;
    }
}

fn write_motor(ffi: &mut FfiJoint3D, motor: Option<JointMotor>) {
    if let Some(motor) = motor {
        ffi.has_motor = 1;
        ffi.motor_target_velocity = motor.target_velocity;
        ffi.motor_target_position = motor.target_position;
        ffi.motor_stiffness = motor.stiffness;
        ffi.motor_damping = motor.damping;
        ffi.motor_max_force = motor.max_force;
    }
}

fn joint_to_ffi(joint: &Joint3D) -> Result<FfiJoint3D, StatusCode> {
    let motor = JointMotor::default();
    let mut ffi = FfiJoint3D {
        body_a: FfiEntity::from(joint.body_a()).0,
        body_b: FfiEntity::from(joint.body_b()).0,
        anchor_a: joint.anchor_a().to_script(),
        anchor_b: joint.anchor_b().to_script(),
        axis: Vector3::UNIT_Y,
        min_limit: 0.0,
        max_limit: 0.0,
        twist_min: 0.0,
        twist_max: 0.0,
        motor_target_velocity: motor.target_velocity,
        motor_target_position: motor.target_position,
        motor_stiffness: motor.stiffness,
        motor_damping: motor.damping,
        motor_max_force: motor.max_force,
        rest_length: 0.0,
        stiffness: 0.0,
        damping: 0.0,
        break_force: joint.break_force().unwrap_or(0.0),
        break_torque: joint.break_torque().unwrap_or(0.0),
        kind: FfiJointKind3D::FIXED,
        has_limits: 0,
        has_twist_limits: 0,
        has_motor: 0,
        has_break_force: u8::from(joint.break_force().is_some()),
        has_break_torque: u8::from(joint.break_torque().is_some()),
        enable_collision: u8::from(joint.enable_collision()),
        broken: u8::from(joint.broken()),
    };
    match joint.kind() {
        JointKind3D::Fixed => {}
        JointKind3D::Revolute { axis, limits, motor } => {
            ffi.kind = FfiJointKind3D::REVOLUTE;
            ffi.axis = axis.to_script();
            write_limits(&mut ffi, *limits);
            write_motor(&mut ffi, *motor);
        }
        JointKind3D::Prismatic { axis, limits, motor } => {
            ffi.kind = FfiJointKind3D::PRISMATIC;
            ffi.axis = axis.to_script();
            write_limits(&mut ffi, *limits);
            write_motor(&mut ffi, *motor);
        }
        JointKind3D::Spherical {
            swing_limit,
            twist_limits,
        } => {
            ffi.kind = FfiJointKind3D::SPHERICAL;
            if let Some(limit) = swing_limit {
                ffi.has_limits = 1;
                ffi.max_limit = *limit;
            }
            if let Some((min, max)) = twist_limits {
                ffi.has_twist_limits = 1;
                ffi.twist_min = *min;
                ffi.twist_max = *max;
            }
        }
        JointKind3D::Rope {
            min_distance,
            max_distance,
        } => {
            ffi.kind = FfiJointKind3D::ROPE;
            ffi.min_limit = *min_distance;
            ffi.max_limit = *max_distance;
        }
        JointKind3D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            ffi.kind = FfiJointKind3D::SPRING;
            ffi.rest_length = *rest_length;
            ffi.stiffness = *stiffness;
            ffi.damping = *damping;
        }
        _ => {
            set_last_error("joint kind has no C ABI form");
            return Err(StatusCode::Unsupported);
        }
    }
    Ok(ffi)
}

/// Copy the entity's `Joint3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint3d_get(entity: FfiEntity, out: Out<'_, FfiJoint3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_joint(Entity::from(entity), joint_to_ffi).flatten() {
            Ok(ffi) => {
                out.write(ffi);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Overwrite the writable fields of the entity's `Joint3D` with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint3d_set(entity: FfiEntity, data: In<'_, FfiJoint3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let write = match joint_from_ffi(data) {
            Ok(write) => write,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        if script_commands::is_deferred() {
            let mut joint = match read_joint(entity, Joint3D::clone) {
                Ok(joint) => joint,
                Err(status) => return status,
            };
            apply_joint(&mut joint, write.clone());
            overlay_record_joint(entity, joint);
            script_commands::push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut joint) = world.get_component_mut::<Joint3D>(entity)
                {
                    apply_joint(&mut joint, write);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<Joint3D>(entity) {
                Some(mut joint) => {
                    apply_joint(&mut joint, write);
                    StatusCode::Ok
                }
                None => missing_joint(),
            }
        })
        .unwrap_or_else(no_world)
    })
}

/// Remove the `Joint3D` component from an entity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint3d_remove(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        let alive = read_world(|world| world.is_alive(entity));
        match alive {
            None => return no_world(),
            Some(false) => {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            Some(true) => {}
        }
        if script_commands::is_deferred() {
            overlay_record_joint_removed(entity);
            script_commands::push_world_command(move |world| {
                if world.is_alive(entity) {
                    world.remove_component::<Joint3D>(entity);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            world.remove_component::<Joint3D>(entity);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}
