use acacia_core::Entity;
use acacia_physics_core::JointMotor;
use acacia_physics2d::components::{Joint2D, JointType2D};
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::validation::{
    invalid_arg, require_finite, require_non_negative, require_non_zero_vec2, require_positive,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec2;

use crate::ffi_types::{FfiJoint2D, FfiJointType2D};

use super::types::JOINT_2D_KEY;

fn joint_type_to_ffi(jt: &JointType2D) -> FfiJointType2D {
    match jt {
        JointType2D::Fixed => FfiJointType2D::FIXED,
        JointType2D::Revolute { .. } => FfiJointType2D::REVOLUTE,
        JointType2D::Prismatic { .. } => FfiJointType2D::PRISMATIC,
        JointType2D::Distance { .. } => FfiJointType2D::DISTANCE,
        JointType2D::Spring { .. } => FfiJointType2D::SPRING,
    }
}

fn joint_to_ffi(joint: &Joint2D) -> FfiJoint2D {
    let mut ffi = FfiJoint2D {
        connected_entity: FfiEntity::from(joint.body_b).0,
        joint_type: joint_type_to_ffi(&joint.joint_type),
        anchor_a_x: joint.anchor_a.x,
        anchor_a_y: joint.anchor_a.y,
        anchor_b_x: joint.anchor_b.x,
        anchor_b_y: joint.anchor_b.y,
        axis_x: 1.0,
        axis_y: 0.0,
        min_limit: 0.0,
        max_limit: 0.0,
        stiffness: 0.0,
        damping: 0.0,
        max_force: f32::MAX,
        break_force: joint.break_force.unwrap_or(f32::MAX),
        break_torque: joint.break_torque.unwrap_or(f32::MAX),
        enable_collision: u8::from(joint.enable_collision),
        has_limits: 0,
        has_motor: 0,
    };
    match &joint.joint_type {
        JointType2D::Fixed => {}
        JointType2D::Revolute { limits, motor } => {
            if let Some((min, max)) = limits {
                ffi.has_limits = 1;
                ffi.min_limit = *min;
                ffi.max_limit = *max;
            }
            if let Some(m) = motor {
                ffi.has_motor = 1;
                ffi.stiffness = m.stiffness;
                ffi.damping = m.damping;
                ffi.max_force = m.max_force;
            }
        }
        JointType2D::Prismatic { axis, limits, motor } => {
            ffi.axis_x = axis.x;
            ffi.axis_y = axis.y;
            if let Some((min, max)) = limits {
                ffi.has_limits = 1;
                ffi.min_limit = *min;
                ffi.max_limit = *max;
            }
            if let Some(m) = motor {
                ffi.has_motor = 1;
                ffi.stiffness = m.stiffness;
                ffi.damping = m.damping;
                ffi.max_force = m.max_force;
            }
        }
        JointType2D::Distance { max_distance } => {
            ffi.max_limit = *max_distance;
        }
        JointType2D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            ffi.min_limit = *rest_length;
            ffi.stiffness = *stiffness;
            ffi.damping = *damping;
        }
    }
    ffi
}

fn optional_break_threshold(value: f32, name: &str) -> Result<Option<f32>, StatusCode> {
    if value >= f32::MAX {
        Ok(None)
    } else {
        Ok(Some(require_positive(value, name)?))
    }
}

fn motor_from_ffi(ffi: FfiJoint2D) -> Result<Option<JointMotor>, StatusCode> {
    if ffi.has_motor == 0 {
        return Ok(None);
    }
    Ok(Some(JointMotor {
        stiffness: require_non_negative(ffi.stiffness, "2D joint motor stiffness")?,
        damping: require_non_negative(ffi.damping, "2D joint motor damping")?,
        max_force: require_positive(ffi.max_force, "2D joint motor max force")?,
        ..Default::default()
    }))
}

fn limits_from_ffi(ffi: FfiJoint2D) -> Result<Option<(f32, f32)>, StatusCode> {
    if ffi.has_limits == 0 {
        return Ok(None);
    }
    let min = require_finite(ffi.min_limit, "2D joint min limit")?;
    let max = require_finite(ffi.max_limit, "2D joint max limit")?;
    if min > max {
        return invalid_arg("2D joint min limit must not exceed max limit");
    }
    Ok(Some((min, max)))
}

fn ffi_to_joint(ffi: FfiJoint2D) -> Result<Joint2D, StatusCode> {
    let anchor_a = Vec2::new(
        require_finite(ffi.anchor_a_x, "2D joint anchor A x")?,
        require_finite(ffi.anchor_a_y, "2D joint anchor A y")?,
    );
    let anchor_b = Vec2::new(
        require_finite(ffi.anchor_b_x, "2D joint anchor B x")?,
        require_finite(ffi.anchor_b_y, "2D joint anchor B y")?,
    );

    let joint_type = match ffi.joint_type {
        FfiJointType2D::FIXED => JointType2D::Fixed,
        FfiJointType2D::REVOLUTE => JointType2D::Revolute {
            limits: limits_from_ffi(ffi)?,
            motor: motor_from_ffi(ffi)?,
        },
        FfiJointType2D::PRISMATIC => JointType2D::Prismatic {
            axis: require_non_zero_vec2(Vec2::new(ffi.axis_x, ffi.axis_y), "2D joint prismatic axis")?,
            limits: limits_from_ffi(ffi)?,
            motor: motor_from_ffi(ffi)?,
        },
        FfiJointType2D::DISTANCE => JointType2D::Distance {
            max_distance: require_positive(ffi.max_limit, "2D distance joint max distance")?,
        },
        FfiJointType2D::SPRING => JointType2D::Spring {
            rest_length: require_positive(ffi.min_limit, "2D spring joint rest length")?,
            stiffness: require_non_negative(ffi.stiffness, "2D spring joint stiffness")?,
            damping: require_non_negative(ffi.damping, "2D spring joint damping")?,
        },
        _ => return invalid_arg("invalid JointType2D"),
    };

    Ok(Joint2D {
        body_a: Entity::from(FfiEntity(0)),
        body_b: Entity::from(FfiEntity(ffi.connected_entity)),
        joint_type,
        anchor_a,
        anchor_b,
        break_force: optional_break_threshold(ffi.break_force, "2D joint break force")?,
        break_torque: optional_break_threshold(ffi.break_torque, "2D joint break torque")?,
        enable_collision: ffi.enable_collision != 0,
        broken: false,
    })
}

/// Read the entity's `Joint2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint2d_get(entity: FfiEntity, out: Out<'_, FfiJoint2D>) -> StatusCode {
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
            if let Some(joint) = script_commands::overlay_get_value(e, JOINT_2D_KEY) {
                out.write(joint);
                return StatusCode::Ok;
            }
            match world.get_component::<Joint2D>(e) {
                Some(joint) => {
                    out.write(joint_to_ffi(&joint));
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no Joint2D");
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

/// Write the entity's `Joint2D`. Adds the component if missing. The
/// `body_a` field is preserved from any pre-existing `Joint2D` on the entity
/// (the FFI struct does not carry it — the script-side model is that
/// `body_a` is the joint-owning entity itself).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint2d_set(entity: FfiEntity, data: In<'_, FfiJoint2D>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let ffi = *data;
        let joint_template = match ffi_to_joint(ffi) {
            Ok(joint) => joint,
            Err(status) => return status,
        };
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                script_commands::overlay_record_value(e, JOINT_2D_KEY, ffi);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        let mut new_joint = joint_template.clone();
                        new_joint.body_a = world.get_component::<Joint2D>(e).map(|prev| prev.body_a).unwrap_or(e);
                        world.add_component(e, new_joint);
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
            let mut new_joint = joint_template;
            new_joint.body_a = world.get_component::<Joint2D>(e).map(|prev| prev.body_a).unwrap_or(e);
            world.add_component(e, new_joint);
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

/// Remove the `Joint2D` component from an entity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint2d_remove(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            world.remove_component::<Joint2D>(e);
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
