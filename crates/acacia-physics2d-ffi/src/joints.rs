//! `Joint2D` exports. A script reads and writes the joint of an entity that
//! has one; a deferred write lands in the overlay at once and in the world
//! when the dispatch ends. Only the physics step breaks a joint, so a write
//! keeps the joint's `broken` state.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics_core::JointMotor;
use acacia_physics2d::{Joint2D, JointKind2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::validation::{
    bool_from_u8, invalid_arg, require_finite, require_finite_vec2, require_non_negative, require_non_zero_vec2,
    require_positive,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

use crate::ffi_types::{FfiJoint2D, FfiJointKind2D};
use crate::overlays::{overlay_observe_joint, overlay_record_joint, overlay_record_joint_removed};

const MISSING_JOINT: &str = "entity has no Joint2D";

/// Every writable `Joint2D` field, validated.
#[derive(Clone)]
struct JointWrite {
    body_a: Entity,
    body_b: Entity,
    kind: JointKind2D,
    anchor_a: Vec2,
    anchor_b: Vec2,
    break_force: Option<f32>,
    break_torque: Option<f32>,
    enable_collision: bool,
}

fn apply_joint(joint: &mut Joint2D, write: JointWrite) {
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

/// Run `read` on the entity's `Joint2D` as the script sees it.
fn read_joint<T, F: FnOnce(&Joint2D) -> T>(entity: Entity, read: F) -> Result<T, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let live = |read: F| {
            let joint = world.get_component::<Joint2D>(entity).ok_or_else(missing_joint)?;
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

fn motor(ffi: &FfiJoint2D) -> Result<Option<JointMotor>, StatusCode> {
    if !bool_from_u8(ffi.has_motor, "joint motor flag")? {
        return Ok(None);
    }
    Ok(Some(JointMotor {
        target_velocity: require_finite(ffi.motor_target_velocity, "joint motor target velocity")?,
        target_position: require_finite(ffi.motor_target_position, "joint motor target position")?,
        stiffness: require_non_negative(ffi.motor_stiffness, "joint motor stiffness")?,
        damping: require_non_negative(ffi.motor_damping, "joint motor damping")?,
        max_force: require_positive(ffi.motor_max_force, "joint motor max force")?,
    }))
}

fn break_limit(has: u8, value: f32, name: &str) -> Result<Option<f32>, StatusCode> {
    if bool_from_u8(has, &format!("{name} flag"))? {
        require_positive(value, name).map(Some)
    } else {
        Ok(None)
    }
}

fn kind_from_ffi(ffi: &FfiJoint2D) -> Result<JointKind2D, StatusCode> {
    match ffi.kind {
        FfiJointKind2D::FIXED => Ok(JointKind2D::Fixed),
        FfiJointKind2D::REVOLUTE => Ok(JointKind2D::Revolute {
            limits: limits(ffi.has_limits, ffi.min_limit, ffi.max_limit, "revolute joint limits")?,
            motor: motor(ffi)?,
        }),
        FfiJointKind2D::PRISMATIC => Ok(JointKind2D::Prismatic {
            axis: require_non_zero_vec2(ffi.axis.to_glam(), "prismatic joint axis")?,
            limits: limits(ffi.has_limits, ffi.min_limit, ffi.max_limit, "prismatic joint limits")?,
            motor: motor(ffi)?,
        }),
        FfiJointKind2D::DISTANCE => Ok(JointKind2D::Distance {
            max_distance: require_positive(ffi.max_limit, "distance joint maximum distance")?,
        }),
        FfiJointKind2D::SPRING => Ok(JointKind2D::Spring {
            rest_length: require_positive(ffi.rest_length, "spring joint rest length")?,
            stiffness: require_non_negative(ffi.stiffness, "spring joint stiffness")?,
            damping: require_non_negative(ffi.damping, "spring joint damping")?,
        }),
        _ => invalid_arg("joint kind is not a JointKind2D"),
    }
}

fn joint_from_ffi(ffi: &FfiJoint2D) -> Result<JointWrite, StatusCode> {
    Ok(JointWrite {
        body_a: Entity::from(FfiEntity(ffi.body_a)),
        body_b: Entity::from(FfiEntity(ffi.body_b)),
        kind: kind_from_ffi(ffi)?,
        anchor_a: require_finite_vec2(ffi.anchor_a.to_glam(), "joint anchor a")?,
        anchor_b: require_finite_vec2(ffi.anchor_b.to_glam(), "joint anchor b")?,
        break_force: break_limit(ffi.has_break_force, ffi.break_force, "joint break force")?,
        break_torque: break_limit(ffi.has_break_torque, ffi.break_torque, "joint break torque")?,
        enable_collision: bool_from_u8(ffi.enable_collision, "joint enable_collision")?,
    })
}

fn write_limits(ffi: &mut FfiJoint2D, limits: Option<(f32, f32)>) {
    if let Some((min, max)) = limits {
        ffi.has_limits = 1;
        ffi.min_limit = min;
        ffi.max_limit = max;
    }
}

fn write_motor(ffi: &mut FfiJoint2D, motor: Option<JointMotor>) {
    if let Some(motor) = motor {
        ffi.has_motor = 1;
        ffi.motor_target_velocity = motor.target_velocity;
        ffi.motor_target_position = motor.target_position;
        ffi.motor_stiffness = motor.stiffness;
        ffi.motor_damping = motor.damping;
        ffi.motor_max_force = motor.max_force;
    }
}

fn joint_to_ffi(joint: &Joint2D) -> Result<FfiJoint2D, StatusCode> {
    let motor = JointMotor::default();
    let mut ffi = FfiJoint2D {
        body_a: FfiEntity::from(joint.body_a()).0,
        body_b: FfiEntity::from(joint.body_b()).0,
        anchor_a: joint.anchor_a().to_script(),
        anchor_b: joint.anchor_b().to_script(),
        axis: Vector2::UNIT_X,
        min_limit: 0.0,
        max_limit: 0.0,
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
        kind: FfiJointKind2D::FIXED,
        has_limits: 0,
        has_motor: 0,
        has_break_force: u8::from(joint.break_force().is_some()),
        has_break_torque: u8::from(joint.break_torque().is_some()),
        enable_collision: u8::from(joint.enable_collision()),
        broken: u8::from(joint.broken()),
        pad0: 0,
    };
    match joint.kind() {
        JointKind2D::Fixed => {}
        JointKind2D::Revolute { limits, motor } => {
            ffi.kind = FfiJointKind2D::REVOLUTE;
            write_limits(&mut ffi, *limits);
            write_motor(&mut ffi, *motor);
        }
        JointKind2D::Prismatic { axis, limits, motor } => {
            ffi.kind = FfiJointKind2D::PRISMATIC;
            ffi.axis = axis.to_script();
            write_limits(&mut ffi, *limits);
            write_motor(&mut ffi, *motor);
        }
        JointKind2D::Distance { max_distance } => {
            ffi.kind = FfiJointKind2D::DISTANCE;
            ffi.max_limit = *max_distance;
        }
        JointKind2D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            ffi.kind = FfiJointKind2D::SPRING;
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

/// Copy the entity's `Joint2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint2d_get(entity: FfiEntity, out: Out<'_, FfiJoint2D>) -> StatusCode {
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

/// Overwrite the writable fields of the entity's `Joint2D` with `data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint2d_set(entity: FfiEntity, data: In<'_, FfiJoint2D>) -> StatusCode {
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
            let mut joint = match read_joint(entity, Joint2D::clone) {
                Ok(joint) => joint,
                Err(status) => return status,
            };
            apply_joint(&mut joint, write.clone());
            overlay_record_joint(entity, joint);
            script_commands::push_world_command(move |world| {
                if world.is_alive(entity)
                    && let Some(mut joint) = world.get_component_mut::<Joint2D>(entity)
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
            match world.get_component_mut::<Joint2D>(entity) {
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

/// Remove the `Joint2D` component from an entity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint2d_remove(entity: FfiEntity) -> StatusCode {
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
                    world.remove_component::<Joint2D>(entity);
                }
            });
            return StatusCode::Ok;
        }
        write_world(|world| {
            world.remove_component::<Joint2D>(entity);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}
