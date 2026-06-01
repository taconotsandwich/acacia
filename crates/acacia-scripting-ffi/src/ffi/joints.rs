use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiJoint, FfiJointType};

pub(crate) fn write_joint(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: FfiJoint,
) {
    world.add_component(entity, ffi_to_joint(data));
}

pub(crate) fn remove_joint(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    world.remove_component::<acacia_physics::Joint>(entity);
}

/// Copy the entity's `Joint` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiJoint`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_joint_get(entity: FfiEntity, out: *mut FfiJoint) -> StatusCode {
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
        if script_commands::is_deferred() {
            if let Some(joint) = script_commands::overlay_get_joint(e) {
                return match joint {
                    Some(joint) => {
                        unsafe { *out = joint };
                        StatusCode::Ok
                    }
                    None => {
                        set_last_error("entity has no Joint");
                        StatusCode::ComponentNotFound
                    }
                };
            }
        }
        match world.get_component::<acacia_physics::Joint>(e) {
            Some(joint) => {
                unsafe { *out = joint_to_ffi(joint) };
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
}

/// Overwrite the entity's `Joint` with the value at `data`.
/// If the entity does not have a `Joint`, one is added.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiJoint`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_joint_set(entity: FfiEntity, data: *const FfiJoint) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_joint = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_joint(e, ffi_joint);
            crate::domain_commands::push_domain_command(
                crate::domain_commands::DomainCommand::SetJoint {
                    entity: e,
                    data: ffi_joint,
                },
            );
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
}

/// Remove the `Joint` component from an entity.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_joint_remove(entity: FfiEntity) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_joint_removed(e);
            crate::domain_commands::push_domain_command(
                crate::domain_commands::DomainCommand::RemoveJoint { entity: e },
            );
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
}

fn joint_type_to_ffi(jt: &acacia_physics::JointType) -> FfiJointType {
    match jt {
        acacia_physics::JointType::Fixed => FfiJointType::FIXED,
        acacia_physics::JointType::Revolute { .. } => FfiJointType::REVOLUTE,
        acacia_physics::JointType::Prismatic { .. } => FfiJointType::PRISMATIC,
        acacia_physics::JointType::Spherical { .. } => FfiJointType::SPHERICAL,
        acacia_physics::JointType::Generic { .. } => FfiJointType::GENERIC,
        acacia_physics::JointType::Rope { .. } => FfiJointType::ROPE,
        acacia_physics::JointType::Spring { .. } => FfiJointType::SPRING,
    }
}

fn joint_to_ffi(joint: &acacia_physics::Joint) -> FfiJoint {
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
        acacia_physics::JointType::Fixed => {}
        acacia_physics::JointType::Revolute {
            axis,
            limits,
            motor,
        } => {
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
        acacia_physics::JointType::Prismatic {
            axis,
            limits,
            motor,
        } => {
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
        acacia_physics::JointType::Spherical {
            swing_limit,
            twist_limits: _,
        } => {
            if let Some(limit) = swing_limit {
                ffi.has_limits = 1;
                ffi.max_limit = *limit;
            }
        }
        acacia_physics::JointType::Generic { .. } => {
            // Generic joints are complex; expose only the type discriminant for now.
        }
        acacia_physics::JointType::Rope {
            min_distance,
            max_distance,
        } => {
            ffi.min_limit = *min_distance;
            ffi.max_limit = *max_distance;
        }
        acacia_physics::JointType::Spring {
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

fn ffi_to_joint(ffi: FfiJoint) -> acacia_physics::Joint {
    let joint_type = if ffi.joint_type == FfiJointType::REVOLUTE {
        acacia_physics::JointType::Revolute {
            axis: glam::Vec3::new(ffi.axis_x, ffi.axis_y, ffi.axis_z),
            limits: if ffi.has_limits != 0 {
                Some((ffi.min_limit, ffi.max_limit))
            } else {
                None
            },
            motor: if ffi.has_motor != 0 {
                Some(acacia_physics::JointMotor {
                    stiffness: ffi.stiffness,
                    damping: ffi.damping,
                    max_force: ffi.max_force,
                    ..Default::default()
                })
            } else {
                None
            },
        }
    } else if ffi.joint_type == FfiJointType::PRISMATIC {
        acacia_physics::JointType::Prismatic {
            axis: glam::Vec3::new(ffi.axis_x, ffi.axis_y, ffi.axis_z),
            limits: if ffi.has_limits != 0 {
                Some((ffi.min_limit, ffi.max_limit))
            } else {
                None
            },
            motor: if ffi.has_motor != 0 {
                Some(acacia_physics::JointMotor {
                    stiffness: ffi.stiffness,
                    damping: ffi.damping,
                    max_force: ffi.max_force,
                    ..Default::default()
                })
            } else {
                None
            },
        }
    } else if ffi.joint_type == FfiJointType::SPHERICAL {
        acacia_physics::JointType::Spherical {
            swing_limit: if ffi.has_limits != 0 {
                Some(ffi.max_limit)
            } else {
                None
            },
            twist_limits: None,
        }
    } else if ffi.joint_type == FfiJointType::GENERIC {
        acacia_physics::JointType::Generic {
            locked_axes: acacia_physics::JointAxesMask::empty(),
            linear_limits: [None; 3],
            angular_limits: [None; 3],
            motors: [None, None, None, None, None, None],
        }
    } else if ffi.joint_type == FfiJointType::ROPE {
        acacia_physics::JointType::Rope {
            min_distance: ffi.min_limit,
            max_distance: ffi.max_limit,
        }
    } else if ffi.joint_type == FfiJointType::SPRING {
        acacia_physics::JointType::Spring {
            rest_length: ffi.min_limit,
            stiffness: ffi.stiffness,
            damping: ffi.damping,
        }
    } else {
        acacia_physics::JointType::Fixed
    };

    acacia_physics::Joint {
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_physics::Joint>("Joint");
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        let _ = crate::domain_commands::take_domain_commands();
    }

    fn sample_joint(max_limit: f32) -> FfiJoint {
        FfiJoint {
            connected_entity: 0,
            joint_type: FfiJointType::ROPE,
            anchor_a_x: 0.0,
            anchor_a_y: 0.0,
            anchor_a_z: 0.0,
            anchor_b_x: 0.0,
            anchor_b_y: 0.0,
            anchor_b_z: 0.0,
            axis_x: 0.0,
            axis_y: 1.0,
            axis_z: 0.0,
            min_limit: 0.0,
            max_limit,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
            break_force: f32::MAX,
            break_torque: f32::MAX,
            enable_collision: 0,
            has_limits: 0,
            has_motor: 0,
        }
    }

    #[test]
    fn deferred_joint_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, ffi_to_joint(sample_joint(1.0)));

        enter_deferred();
        begin_script_overlay();

        let joint = sample_joint(5.0);
        assert_eq!(
            unsafe { acacia_joint_set(entity, &joint as *const FfiJoint) },
            StatusCode::Ok
        );

        let mut out = sample_joint(0.0);
        assert_eq!(
            unsafe { acacia_joint_get(entity, &mut out as *mut FfiJoint) },
            StatusCode::Ok
        );
        assert_eq!(out.max_limit, 5.0);

        match world.get_component::<acacia_physics::Joint>(e) {
            Some(acacia_physics::Joint {
                joint_type: acacia_physics::JointType::Rope { max_distance, .. },
                ..
            }) => assert_eq!(*max_distance, 1.0),
            other => panic!("expected live rope joint before flush, got {other:?}"),
        }

        end_script_overlay();
        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        match world.get_component::<acacia_physics::Joint>(e) {
            Some(acacia_physics::Joint {
                joint_type: acacia_physics::JointType::Rope { max_distance, .. },
                ..
            }) => assert_eq!(*max_distance, 5.0),
            other => panic!("expected flushed rope joint, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }
}
