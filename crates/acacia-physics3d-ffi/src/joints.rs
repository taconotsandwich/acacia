use crate::ffi_types::FfiJoint;
use crate::ffi_types::FfiJointType3D;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{StatusCode, report};

fn write_joint(world: &mut acacia_ecs::World, entity: acacia_core::Entity, data: FfiJoint) {
    let mut joint = ffi_to_joint(data);
    joint.body_a = world
        .get_component::<acacia_physics3d::Joint3D>(entity)
        .map(|prev| prev.body_a)
        .unwrap_or(entity);
    world.add_component(entity, joint);
}

fn remove_joint(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    world.remove_component::<acacia_physics3d::Joint3D>(entity);
}

/// Copy the entity's `Joint3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint3d_get(entity: FfiEntity, out: Out<'_, FfiJoint>) -> StatusCode {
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
            if script_commands::is_deferred()
                && let Some(joint) = crate::overlays::overlay_get_joint(e)
            {
                return match joint {
                    Some(joint) => {
                        out.write(joint);
                        StatusCode::Ok
                    }
                    None => {
                        set_last_error("entity has no Joint");
                        StatusCode::ComponentNotFound
                    }
                };
            }
            match world.get_component::<acacia_physics3d::Joint3D>(e) {
                Some(joint) => {
                    out.write(joint_to_ffi(&joint));
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no Joint");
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

/// Overwrite the entity's `Joint3D` with the value at `data`.
/// If the entity does not have a `Joint3D`, one is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint3d_set(entity: FfiEntity, data: In<'_, FfiJoint>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi_joint = *data;
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                crate::overlays::overlay_record_joint(e, ffi_joint);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        write_joint(world, e, ffi_joint);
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
            write_joint(world, e, ffi_joint);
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

/// Remove the `Joint3D` component from an entity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_joint3d_remove(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                crate::overlays::overlay_record_joint_removed(e);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        remove_joint(world, e);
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
            remove_joint(world, e);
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

fn joint_type_to_ffi(jt: &acacia_physics3d::JointType3D) -> FfiJointType3D {
    match jt {
        acacia_physics3d::JointType3D::Fixed => FfiJointType3D::FIXED,
        acacia_physics3d::JointType3D::Revolute { .. } => FfiJointType3D::REVOLUTE,
        acacia_physics3d::JointType3D::Prismatic { .. } => FfiJointType3D::PRISMATIC,
        acacia_physics3d::JointType3D::Spherical { .. } => FfiJointType3D::SPHERICAL,
        acacia_physics3d::JointType3D::Generic { .. } => FfiJointType3D::GENERIC,
        acacia_physics3d::JointType3D::Rope { .. } => FfiJointType3D::ROPE,
        acacia_physics3d::JointType3D::Spring { .. } => FfiJointType3D::SPRING,
    }
}

fn joint_to_ffi(joint: &acacia_physics3d::Joint3D) -> FfiJoint {
    let mut ffi = FfiJoint {
        connected_entity: FfiEntity::from(joint.body_b).0,
        joint_type: joint_type_to_ffi(&joint.joint_type),
        anchor_a_x: joint.anchor_a.x,
        anchor_a_y: joint.anchor_a.y,
        anchor_a_z: joint.anchor_a.z,
        anchor_b_x: joint.anchor_b.x,
        anchor_b_y: joint.anchor_b.y,
        anchor_b_z: joint.anchor_b.z,
        axis_x: 0.0,
        axis_y: 1.0,
        axis_z: 0.0,
        min_limit: 0.0,
        max_limit: 0.0,
        stiffness: 0.0,
        damping: 0.0,
        max_force: f32::MAX,
        break_force: joint.break_force.unwrap_or(f32::MAX),
        break_torque: joint.break_torque.unwrap_or(f32::MAX),
        enable_collision: if joint.enable_collision { 1 } else { 0 },
        has_limits: 0,
        has_motor: 0,
    };

    match &joint.joint_type {
        acacia_physics3d::JointType3D::Fixed => {}
        acacia_physics3d::JointType3D::Revolute { axis, limits, motor } => {
            ffi.axis_x = axis.x;
            ffi.axis_y = axis.y;
            ffi.axis_z = axis.z;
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
        acacia_physics3d::JointType3D::Prismatic { axis, limits, motor } => {
            ffi.axis_x = axis.x;
            ffi.axis_y = axis.y;
            ffi.axis_z = axis.z;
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
        acacia_physics3d::JointType3D::Spherical {
            swing_limit,
            twist_limits: _,
        } => {
            if let Some(limit) = swing_limit {
                ffi.has_limits = 1;
                ffi.max_limit = *limit;
            }
        }
        acacia_physics3d::JointType3D::Generic { .. } => {
            // Generic joints are complex; expose only the type discriminant for now.
        }
        acacia_physics3d::JointType3D::Rope {
            min_distance,
            max_distance,
        } => {
            ffi.min_limit = *min_distance;
            ffi.max_limit = *max_distance;
        }
        acacia_physics3d::JointType3D::Spring {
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

fn ffi_to_joint(ffi: FfiJoint) -> acacia_physics3d::Joint3D {
    let joint_type = if ffi.joint_type == FfiJointType3D::REVOLUTE {
        acacia_physics3d::JointType3D::Revolute {
            axis: glam::Vec3::new(ffi.axis_x, ffi.axis_y, ffi.axis_z),
            limits: if ffi.has_limits != 0 {
                Some((ffi.min_limit, ffi.max_limit))
            } else {
                None
            },
            motor: if ffi.has_motor != 0 {
                Some(acacia_physics_core::JointMotor {
                    stiffness: ffi.stiffness,
                    damping: ffi.damping,
                    max_force: ffi.max_force,
                    ..Default::default()
                })
            } else {
                None
            },
        }
    } else if ffi.joint_type == FfiJointType3D::PRISMATIC {
        acacia_physics3d::JointType3D::Prismatic {
            axis: glam::Vec3::new(ffi.axis_x, ffi.axis_y, ffi.axis_z),
            limits: if ffi.has_limits != 0 {
                Some((ffi.min_limit, ffi.max_limit))
            } else {
                None
            },
            motor: if ffi.has_motor != 0 {
                Some(acacia_physics_core::JointMotor {
                    stiffness: ffi.stiffness,
                    damping: ffi.damping,
                    max_force: ffi.max_force,
                    ..Default::default()
                })
            } else {
                None
            },
        }
    } else if ffi.joint_type == FfiJointType3D::SPHERICAL {
        acacia_physics3d::JointType3D::Spherical {
            swing_limit: if ffi.has_limits != 0 { Some(ffi.max_limit) } else { None },
            twist_limits: None,
        }
    } else if ffi.joint_type == FfiJointType3D::GENERIC {
        acacia_physics3d::JointType3D::Generic {
            locked_axes: acacia_physics3d::JointAxesMask::empty(),
            linear_limits: [None; 3],
            angular_limits: [None; 3],
            motors: [None, None, None, None, None, None],
        }
    } else if ffi.joint_type == FfiJointType3D::ROPE {
        acacia_physics3d::JointType3D::Rope {
            min_distance: ffi.min_limit,
            max_distance: ffi.max_limit,
        }
    } else if ffi.joint_type == FfiJointType3D::SPRING {
        acacia_physics3d::JointType3D::Spring {
            rest_length: ffi.min_limit,
            stiffness: ffi.stiffness,
            damping: ffi.damping,
        }
    } else {
        acacia_physics3d::JointType3D::Fixed
    };

    acacia_physics3d::Joint3D {
        body_a: acacia_core::Entity::new(0, 0),
        body_b: acacia_core::Entity::from(FfiEntity(ffi.connected_entity)),
        joint_type,
        anchor_a: glam::Vec3::new(ffi.anchor_a_x, ffi.anchor_a_y, ffi.anchor_a_z),
        anchor_b: glam::Vec3::new(ffi.anchor_b_x, ffi.anchor_b_y, ffi.anchor_b_z),
        break_force: if ffi.break_force >= f32::MAX {
            None
        } else {
            Some(ffi.break_force)
        },
        break_torque: if ffi.break_torque >= f32::MAX {
            None
        } else {
            Some(ffi.break_torque)
        },
        enable_collision: ffi.enable_collision != 0,
        broken: false,
    }
}
