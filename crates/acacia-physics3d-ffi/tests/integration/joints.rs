//! The `Joint3D` exports: every joint kind through set and get, the joint's
//! own `broken` state, each joint a script cannot set, and deferred writes.

use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector3};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_physics_core::engine::break_joint;
use acacia_physics3d::{Joint3D, JointKind3D, JointMotor};
use acacia_physics3d_ffi::ffi_types::{FfiJoint3D, FfiJointKind3D};
use acacia_physics3d_ffi::joints::{acacia_joint3d_get, acacia_joint3d_remove, acacia_joint3d_set};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_destroy;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec3;

use crate::written;

/// A kind that names no joint.
const UNKNOWN_KIND: FfiJointKind3D = FfiJointKind3D(6);

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Joint3D>("Joint3D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

/// Give a new entity of `world` the joint `joint`.
fn spawn_joint(world: &mut World, joint: Joint3D) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, joint);
    entity.into()
}

/// The joint `entity` holds in the bound world.
fn stored(scope: &mut WorldScope, entity: FfiEntity) -> Option<Joint3D> {
    scope.with_mut(|world| {
        world
            .get_component::<Joint3D>(Entity::from(entity))
            .map(|joint| joint.clone())
    })
}

/// A joint of `kind` between `body_a` and `body_b` whose every other field
/// holds what `acacia_joint3d_get` reports for a field the joint does not use.
pub(crate) fn ffi_joint(kind: FfiJointKind3D, body_a: FfiEntity, body_b: FfiEntity) -> FfiJoint3D {
    let motor = JointMotor::default();
    FfiJoint3D {
        body_a: body_a.0,
        body_b: body_b.0,
        anchor_a: Vector3::ZERO,
        anchor_b: Vector3::ZERO,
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
        break_force: 0.0,
        break_torque: 0.0,
        kind,
        has_limits: 0,
        has_twist_limits: 0,
        has_motor: 0,
        has_break_force: 0,
        has_break_torque: 0,
        enable_collision: 0,
        broken: 0,
    }
}

/// What `acacia_joint3d_get` reports for `entity`.
fn read(entity: FfiEntity) -> Result<FfiJoint3D, StatusCode> {
    let unread = ffi_joint(UNKNOWN_KIND, FfiEntity(0), FfiEntity(0));
    written(unread, |out| acacia_joint3d_get(entity, out))
}

fn set(entity: FfiEntity, joint: FfiJoint3D) -> StatusCode {
    acacia_joint3d_set(entity, Some(&joint))
}

/// A rope between `body` and itself that keeps it at most `max_distance` away.
fn rope(body: FfiEntity, max_distance: f32) -> FfiJoint3D {
    FfiJoint3D {
        max_limit: max_distance,
        ..ffi_joint(FfiJointKind3D::ROPE, body, body)
    }
}

/// A motor whose target velocity, target position and max force differ from
/// the default motor's.
fn motor(stiffness: f32, damping: f32) -> JointMotor {
    JointMotor {
        target_velocity: 2.0,
        target_position: 0.25,
        stiffness,
        damping,
        max_force: 50.0,
    }
}

/// `ffi` driven by `motor`.
fn with_motor(ffi: FfiJoint3D, motor: JointMotor) -> FfiJoint3D {
    FfiJoint3D {
        has_motor: 1,
        motor_target_velocity: motor.target_velocity,
        motor_target_position: motor.target_position,
        motor_stiffness: motor.stiffness,
        motor_damping: motor.damping,
        motor_max_force: motor.max_force,
        ..ffi
    }
}

/// A joint a script sets and the joint the entity then holds.
struct Accepted {
    ffi: FfiJoint3D,
    stored: Joint3D,
}

fn accepted_joints(a: FfiEntity, b: FfiEntity) -> Vec<Accepted> {
    let base = |kind| ffi_joint(kind, a, b);
    let joint = |kind| {
        Joint3D::default()
            .with_body_a(Entity::from(a))
            .with_body_b(Entity::from(b))
            .with_kind(kind)
    };
    vec![
        Accepted {
            ffi: FfiJoint3D {
                anchor_a: Vector3::new(0.5, 0.0, 0.0),
                anchor_b: Vector3::new(-0.5, 0.0, 0.0),
                has_break_force: 1,
                break_force: 100.0,
                enable_collision: 1,
                ..base(FfiJointKind3D::FIXED)
            },
            stored: joint(JointKind3D::Fixed)
                .with_anchor_a(Vec3::new(0.5, 0.0, 0.0))
                .with_anchor_b(Vec3::new(-0.5, 0.0, 0.0))
                .with_break_force(Some(100.0))
                .with_enable_collision(true),
        },
        Accepted {
            ffi: FfiJoint3D {
                axis: Vector3::UNIT_Z,
                has_limits: 1,
                min_limit: -0.5,
                max_limit: 0.5,
                has_break_torque: 1,
                break_torque: 40.0,
                ..with_motor(base(FfiJointKind3D::REVOLUTE), motor(12.0, 4.5))
            },
            stored: joint(JointKind3D::Revolute {
                axis: Vec3::Z,
                limits: Some((-0.5, 0.5)),
                motor: Some(motor(12.0, 4.5)),
            })
            .with_break_torque(Some(40.0)),
        },
        Accepted {
            ffi: FfiJoint3D {
                axis: Vector3::UNIT_X,
                ..base(FfiJointKind3D::REVOLUTE)
            },
            stored: joint(JointKind3D::Revolute {
                axis: Vec3::X,
                limits: None,
                motor: None,
            }),
        },
        Accepted {
            ffi: FfiJoint3D {
                axis: Vector3::UNIT_X,
                has_limits: 1,
                min_limit: 1.5,
                max_limit: 1.5,
                has_break_force: 1,
                break_force: 10.0,
                has_break_torque: 1,
                break_torque: 20.0,
                ..with_motor(base(FfiJointKind3D::PRISMATIC), motor(8.0, 3.5))
            },
            stored: joint(JointKind3D::Prismatic {
                axis: Vec3::X,
                limits: Some((1.5, 1.5)),
                motor: Some(motor(8.0, 3.5)),
            })
            .with_break_force(Some(10.0))
            .with_break_torque(Some(20.0)),
        },
        Accepted {
            ffi: FfiJoint3D {
                has_limits: 1,
                max_limit: 0.7,
                has_twist_limits: 1,
                twist_min: -0.3,
                twist_max: 0.4,
                ..base(FfiJointKind3D::SPHERICAL)
            },
            stored: joint(JointKind3D::Spherical {
                swing_limit: Some(0.7),
                twist_limits: Some((-0.3, 0.4)),
            }),
        },
        Accepted {
            ffi: base(FfiJointKind3D::SPHERICAL),
            stored: joint(JointKind3D::Spherical {
                swing_limit: None,
                twist_limits: None,
            }),
        },
        Accepted {
            ffi: FfiJoint3D {
                min_limit: 0.5,
                max_limit: 5.0,
                ..base(FfiJointKind3D::ROPE)
            },
            stored: joint(JointKind3D::Rope {
                min_distance: 0.5,
                max_distance: 5.0,
            }),
        },
        Accepted {
            ffi: FfiJoint3D {
                min_limit: 2.0,
                max_limit: 2.0,
                ..base(FfiJointKind3D::ROPE)
            },
            stored: joint(JointKind3D::Rope {
                min_distance: 2.0,
                max_distance: 2.0,
            }),
        },
        Accepted {
            ffi: FfiJoint3D {
                rest_length: 2.0,
                stiffness: 50.0,
                damping: 1.5,
                ..base(FfiJointKind3D::SPRING)
            },
            stored: joint(JointKind3D::Spring {
                rest_length: 2.0,
                stiffness: 50.0,
                damping: 1.5,
            }),
        },
    ]
}

#[test]
fn every_joint_kind_round_trips_through_set_and_get() {
    let mut world = setup_world();
    let body_a = FfiEntity::from(world.spawn());
    let body_b = FfiEntity::from(world.spawn());
    let cases = accepted_joints(body_a, body_b);
    let owners: Vec<FfiEntity> = cases
        .iter()
        .map(|_| spawn_joint(&mut world, Joint3D::default()))
        .collect();
    enter_world(&mut world, |scope| {
        for (case, &owner) in cases.iter().zip(&owners) {
            let kind = case.stored.kind();
            assert_eq!(set(owner, case.ffi), StatusCode::Ok, "{kind:?}");
            assert_eq!(read(owner), Ok(case.ffi), "{kind:?}");
            assert_eq!(stored(scope, owner), Some(case.stored.clone()), "{kind:?}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn a_cleared_flag_ignores_the_values_it_gates() {
    let mut world = setup_world();
    let body = FfiEntity::from(world.spawn());
    let revolute_owner = spawn_joint(&mut world, Joint3D::default());
    let spherical_owner = spawn_joint(&mut world, Joint3D::default());
    let revolute = FfiJoint3D {
        min_limit: 3.0,
        max_limit: -3.0,
        motor_target_velocity: f32::NAN,
        motor_stiffness: -1.0,
        break_force: -1.0,
        break_torque: f32::NAN,
        ..ffi_joint(FfiJointKind3D::REVOLUTE, body, body)
    };
    let spherical = FfiJoint3D {
        max_limit: -1.0,
        twist_min: 1.0,
        twist_max: -1.0,
        ..ffi_joint(FfiJointKind3D::SPHERICAL, body, body)
    };
    enter_world(&mut world, |scope| {
        assert_eq!(set(revolute_owner, revolute), StatusCode::Ok);
        let joint = stored(scope, revolute_owner).expect("the revolute joint stays");
        assert_eq!(
            joint.kind(),
            &JointKind3D::Revolute {
                axis: Vec3::Y,
                limits: None,
                motor: None,
            }
        );
        assert_eq!((joint.break_force(), joint.break_torque()), (None, None));

        assert_eq!(set(spherical_owner, spherical), StatusCode::Ok);
        let joint = stored(scope, spherical_owner).expect("the spherical joint stays");
        assert_eq!(
            joint.kind(),
            &JointKind3D::Spherical {
                swing_limit: None,
                twist_limits: None,
            }
        );
    })
    .expect("no world is bound");
}

#[test]
fn joint_set_keeps_the_broken_state_the_joint_holds() {
    reset_dispatch_state();
    let mut world = setup_world();
    let body = FfiEntity::from(world.spawn());
    let mut broken = Joint3D::default();
    break_joint(&mut broken);
    let broken_owner = spawn_joint(&mut world, broken);
    let intact_owner = spawn_joint(&mut world, Joint3D::default());
    let short = rope(body, 3.0);
    let long = rope(body, 6.0);
    enter_world(&mut world, |scope| {
        assert_eq!(set(broken_owner, FfiJoint3D { broken: 0, ..short }), StatusCode::Ok);
        assert_eq!(read(broken_owner), Ok(FfiJoint3D { broken: 1, ..short }));
        let joint = stored(scope, broken_owner).expect("the broken joint stays");
        assert!(joint.broken(), "a script write never mends a broken joint");
        assert_eq!(
            joint.kind(),
            &JointKind3D::Rope {
                min_distance: 0.0,
                max_distance: 3.0,
            }
        );

        assert_eq!(set(intact_owner, FfiJoint3D { broken: 1, ..short }), StatusCode::Ok);
        assert_eq!(read(intact_owner), Ok(short));
        let joint = stored(scope, intact_owner).expect("the intact joint stays");
        assert!(!joint.broken(), "a script write never breaks a joint");

        enter_deferred();
        begin_script_overlay();
        assert_eq!(set(broken_owner, long), StatusCode::Ok);
        assert_eq!(
            read(broken_owner),
            Ok(FfiJoint3D { broken: 1, ..long }),
            "the pending joint keeps the broken state"
        );
        end_script_overlay();
        exit_deferred();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);

        let joint = stored(scope, broken_owner).expect("the broken joint stays");
        assert!(joint.broken(), "a deferred write never mends a broken joint");
        assert_eq!(
            joint.kind(),
            &JointKind3D::Rope {
                min_distance: 0.0,
                max_distance: 6.0,
            }
        );
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_set_rejects_each_invalid_value_and_keeps_the_joint() {
    let mut world = setup_world();
    let body = FfiEntity::from(world.spawn());
    let start = Joint3D::default()
        .with_body_a(Entity::from(body))
        .with_kind(JointKind3D::Rope {
            min_distance: 0.0,
            max_distance: 1.0,
        });
    let owner = spawn_joint(&mut world, start.clone());
    let base = |kind| ffi_joint(kind, body, body);
    let fixed = base(FfiJointKind3D::FIXED);
    let revolute = base(FfiJointKind3D::REVOLUTE);
    let motorized = with_motor(revolute, JointMotor::default());
    let prismatic = base(FfiJointKind3D::PRISMATIC);
    let spherical = base(FfiJointKind3D::SPHERICAL);
    let rope_joint = rope(body, 1.0);
    let spring = base(FfiJointKind3D::SPRING);
    let cases = [
        (
            FfiJoint3D {
                anchor_a: Vec3::NAN.to_script(),
                ..fixed
            },
            "joint anchor a must contain only finite values",
        ),
        (
            FfiJoint3D {
                anchor_b: Vector3::new(0.0, f32::INFINITY, 0.0),
                ..fixed
            },
            "joint anchor b must contain only finite values",
        ),
        (
            FfiJoint3D {
                enable_collision: 2,
                ..fixed
            },
            "joint enable_collision must be 0 or 1",
        ),
        (
            FfiJoint3D {
                has_break_force: 2,
                ..fixed
            },
            "joint break force flag must be 0 or 1",
        ),
        (
            FfiJoint3D {
                has_break_force: 1,
                break_force: -1.0,
                ..fixed
            },
            "joint break force must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                has_break_torque: 2,
                ..fixed
            },
            "joint break torque flag must be 0 or 1",
        ),
        (
            FfiJoint3D {
                has_break_torque: 1,
                break_torque: f32::NAN,
                ..fixed
            },
            "joint break torque must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                axis: Vector3::ZERO,
                ..revolute
            },
            "revolute joint axis must not be the zero vector",
        ),
        (
            FfiJoint3D {
                has_limits: 2,
                ..revolute
            },
            "revolute joint limits flag must be 0 or 1",
        ),
        (
            FfiJoint3D {
                has_limits: 1,
                min_limit: f32::NAN,
                ..revolute
            },
            "revolute joint limits must be finite",
        ),
        (
            FfiJoint3D {
                has_limits: 1,
                max_limit: f32::INFINITY,
                ..revolute
            },
            "revolute joint limits must be finite",
        ),
        (
            FfiJoint3D {
                has_limits: 1,
                min_limit: 0.5,
                max_limit: -0.5,
                ..revolute
            },
            "revolute joint limits minimum must not exceed the maximum",
        ),
        (
            FfiJoint3D {
                has_motor: 2,
                ..revolute
            },
            "joint motor flag must be 0 or 1",
        ),
        (
            FfiJoint3D {
                motor_target_velocity: f32::NAN,
                ..motorized
            },
            "joint motor target velocity must be finite",
        ),
        (
            FfiJoint3D {
                motor_target_position: f32::INFINITY,
                ..motorized
            },
            "joint motor target position must be finite",
        ),
        (
            FfiJoint3D {
                motor_stiffness: -1.0,
                ..motorized
            },
            "joint motor stiffness must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                motor_damping: -1.0,
                ..motorized
            },
            "joint motor damping must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                motor_max_force: -1.0,
                ..motorized
            },
            "joint motor max force must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                axis: Vector3::ZERO,
                ..prismatic
            },
            "prismatic joint axis must not be the zero vector",
        ),
        (
            FfiJoint3D {
                has_limits: 1,
                min_limit: 2.0,
                max_limit: 1.0,
                ..prismatic
            },
            "prismatic joint limits minimum must not exceed the maximum",
        ),
        (
            FfiJoint3D {
                has_motor: 1,
                motor_damping: -1.0,
                ..prismatic
            },
            "joint motor damping must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                has_limits: 2,
                ..spherical
            },
            "spherical joint swing limit flag must be 0 or 1",
        ),
        (
            FfiJoint3D {
                has_limits: 1,
                max_limit: -0.1,
                ..spherical
            },
            "spherical joint swing limit must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                has_twist_limits: 2,
                ..spherical
            },
            "spherical joint twist limits flag must be 0 or 1",
        ),
        (
            FfiJoint3D {
                has_twist_limits: 1,
                twist_min: 0.4,
                twist_max: -0.4,
                ..spherical
            },
            "spherical joint twist limits minimum must not exceed the maximum",
        ),
        (
            FfiJoint3D {
                min_limit: -0.5,
                ..rope_joint
            },
            "rope joint minimum distance must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                max_limit: f32::NAN,
                ..rope_joint
            },
            "rope joint maximum distance must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                min_limit: 2.0,
                ..rope_joint
            },
            "rope joint minimum distance must not exceed the maximum",
        ),
        (
            FfiJoint3D {
                rest_length: -1.0,
                ..spring
            },
            "spring joint rest length must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                stiffness: -1.0,
                ..spring
            },
            "spring joint stiffness must be finite and non-negative",
        ),
        (
            FfiJoint3D {
                damping: -1.0,
                ..spring
            },
            "spring joint damping must be finite and non-negative",
        ),
        (base(UNKNOWN_KIND), "joint kind is not a JointKind3D"),
    ];
    enter_world(&mut world, |scope| {
        for (joint, error) in cases {
            assert_eq!(set(owner, joint), StatusCode::InvalidArgument, "{error}");
            assert_eq!(peek_last_error(), error);
            assert_eq!(stored(scope, owner), Some(start.clone()), "{error}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn joint_set_without_a_joint_is_component_not_found() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = FfiEntity::from(world.spawn());
    let fixed = ffi_joint(FfiJointKind3D::FIXED, entity, entity);
    enter_world(&mut world, |scope| {
        assert_eq!(set(entity, fixed), StatusCode::ComponentNotFound);
        assert_eq!(peek_last_error(), "entity has no Joint3D");
        assert_eq!(read(entity), Err(StatusCode::ComponentNotFound));

        enter_deferred();
        begin_script_overlay();
        assert_eq!(set(entity, fixed), StatusCode::ComponentNotFound);
        end_script_overlay();
        exit_deferred();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);

        assert_eq!(stored(scope, entity), None, "a script never adds a joint");
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_joint_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_joint(&mut world, Joint3D::default());
    enter_world(&mut world, |scope| {
        let seed = rope(entity, 1.0);
        assert_eq!(set(entity, seed), StatusCode::Ok);

        enter_deferred();
        begin_script_overlay();

        let joint = rope(entity, 5.0);
        assert_eq!(set(entity, joint), StatusCode::Ok);
        assert_eq!(read(entity), Ok(joint), "the deferred joint reads through");
        assert_eq!(
            stored(scope, entity).map(|joint| joint.kind().clone()),
            Some(JointKind3D::Rope {
                min_distance: 0.0,
                max_distance: 1.0,
            }),
            "a deferred write leaves the live joint until the flush"
        );

        end_script_overlay();
        exit_deferred();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);

        assert_eq!(
            stored(scope, entity).map(|joint| joint.kind().clone()),
            Some(JointKind3D::Rope {
                min_distance: 0.0,
                max_distance: 5.0,
            })
        );
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_set_writes_the_bodies_it_is_given() {
    let mut world = setup_world();
    let entity = spawn_joint(&mut world, Joint3D::default());
    let anchor = FfiEntity::from(world.spawn());
    let custom_owner = FfiEntity::from(world.spawn());
    enter_world(&mut world, |scope| {
        assert_eq!(
            set(entity, ffi_joint(FfiJointKind3D::FIXED, entity, anchor)),
            StatusCode::Ok
        );
        let joint = stored(scope, entity).expect("the joint stays");
        assert_eq!(
            (joint.body_a(), joint.body_b()),
            (Entity::from(entity), Entity::from(anchor))
        );

        let updated = FfiJoint3D {
            body_a: custom_owner.0,
            ..rope(anchor, 4.0)
        };
        assert_eq!(set(entity, updated), StatusCode::Ok);
        let joint = stored(scope, entity).expect("the joint stays");
        assert_eq!(
            (joint.body_a(), joint.body_b()),
            (Entity::from(custom_owner), Entity::from(anchor)),
            "a write replaces both bodies"
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_joint_remove_hides_the_joint_until_the_flush_removes_it() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_joint(&mut world, Joint3D::default());
    let fixed = ffi_joint(FfiJointKind3D::FIXED, entity, entity);
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_joint3d_remove(entity), StatusCode::Ok);
        assert_eq!(
            read(entity),
            Err(StatusCode::ComponentNotFound),
            "the script reads its pending removal"
        );
        assert_eq!(set(entity, fixed), StatusCode::ComponentNotFound);
        assert!(stored(scope, entity).is_some(), "the removal waits for the flush");
        end_script_overlay();
        exit_deferred();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);
        assert_eq!(stored(scope, entity), None);

        scope.with_mut(|world| world.add_component(Entity::from(entity), Joint3D::default()));
        assert_eq!(acacia_joint3d_remove(entity), StatusCode::Ok);
        assert_eq!(stored(scope, entity), None, "an immediate removal lands at once");
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_exports_reject_null_pointers_dead_entities_and_a_missing_world() {
    let unbound = FfiEntity(1);
    let fixed = ffi_joint(FfiJointKind3D::FIXED, unbound, unbound);
    assert_eq!(read(unbound), Err(StatusCode::InternalError));
    assert_eq!(peek_last_error(), "no world pointer set");
    assert_eq!(set(unbound, fixed), StatusCode::InternalError);
    assert_eq!(acacia_joint3d_remove(unbound), StatusCode::InternalError);

    let mut world = setup_world();
    let entity = spawn_joint(&mut world, Joint3D::default());
    let dead = spawn_joint(&mut world, Joint3D::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_joint3d_get(entity, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(acacia_joint3d_set(entity, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer");

        assert_eq!(acacia_entity_destroy(dead), StatusCode::Ok);
        assert_eq!(read(dead), Err(StatusCode::EntityDead));
        assert_eq!(peek_last_error(), "entity is not alive");
        assert_eq!(set(dead, fixed), StatusCode::EntityDead);
        assert_eq!(acacia_joint3d_remove(dead), StatusCode::EntityDead);
    })
    .expect("no world is bound");
}
