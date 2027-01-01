//! `Joint2D` through the joint exports, in both the immediate and the deferred
//! path.

use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector2};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_physics_core::JointMotor;
use acacia_physics2d::{Joint2D, JointKind2D};
use acacia_physics2d_ffi::ffi_types::{FfiJoint2D, FfiJointKind2D};
use acacia_physics2d_ffi::joints::{acacia_joint2d_get, acacia_joint2d_remove, acacia_joint2d_set};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec2;

use super::{reset_dispatch_state, setup_world};

/// A joint of `kind` between `body_a` and `body_b` with every field as
/// `acacia_joint2d_get` reports an unused one.
fn joint(kind: FfiJointKind2D, body_a: FfiEntity, body_b: FfiEntity) -> FfiJoint2D {
    let motor = JointMotor::default();
    FfiJoint2D {
        body_a: body_a.0,
        body_b: body_b.0,
        anchor_a: Vector2::ZERO,
        anchor_b: Vector2::ZERO,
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
        break_force: 0.0,
        break_torque: 0.0,
        kind,
        has_limits: 0,
        has_motor: 0,
        has_break_force: 0,
        has_break_torque: 0,
        enable_collision: 0,
        broken: 0,
        pad0: 0,
    }
}

/// Add `joint` to a new entity, as a scene does: scripts do not add one.
fn spawn_joint(world: &mut World, joint: Joint2D) -> FfiEntity {
    let entity = world.spawn();
    world.add_component(entity, joint);
    entity.into()
}

fn distance_joint(owner: Entity, max_distance: f32) -> Joint2D {
    Joint2D::default()
        .with_body_a(owner)
        .with_kind(JointKind2D::Distance { max_distance })
}

fn live_joint(world: &World, entity: FfiEntity) -> Option<Joint2D> {
    world
        .get_component::<Joint2D>(Entity::from(entity))
        .map(|joint| joint.clone())
}

fn get_joint(entity: FfiEntity) -> Result<FfiJoint2D, StatusCode> {
    let mut out = joint(FfiJointKind2D(u8::MAX), FfiEntity(0), FfiEntity(0));
    match acacia_joint2d_get(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// A change to a valid value that makes it one the setter refuses.
type JointEdit = fn(&mut FfiJoint2D);

#[test]
fn joint_null_arguments_report_their_name() {
    let entity = FfiEntity(1);
    assert_eq!(acacia_joint2d_get(entity, Out::null()), StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");
    assert_eq!(acacia_joint2d_set(entity, None), StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "data: null pointer");
}

#[test]
fn joint_round_trips_every_kind() {
    reset_dispatch_state();
    let mut world = setup_world();
    let a = FfiEntity::from(world.spawn());
    let b = FfiEntity::from(world.spawn());
    let entity = spawn_joint(&mut world, Joint2D::default());
    let motor = JointMotor {
        target_velocity: 2.0,
        target_position: 0.25,
        stiffness: 12.0,
        damping: 4.5,
        max_force: 100.0,
    };
    let fixed = FfiJoint2D {
        anchor_a: Vector2::new(1.0, -1.0),
        anchor_b: Vector2::new(-0.5, 2.0),
        has_break_force: 1,
        break_force: 50.0,
        enable_collision: 1,
        ..joint(FfiJointKind2D::FIXED, a, b)
    };
    let revolute = FfiJoint2D {
        has_limits: 1,
        min_limit: -0.5,
        max_limit: 0.5,
        has_motor: 1,
        motor_target_velocity: motor.target_velocity,
        motor_target_position: motor.target_position,
        motor_stiffness: motor.stiffness,
        motor_damping: motor.damping,
        motor_max_force: motor.max_force,
        has_break_torque: 1,
        break_torque: 20.0,
        ..joint(FfiJointKind2D::REVOLUTE, a, b)
    };
    let prismatic = FfiJoint2D {
        axis: Vector2::UNIT_Y,
        has_limits: 1,
        min_limit: 0.0,
        max_limit: 2.0,
        ..joint(FfiJointKind2D::PRISMATIC, b, a)
    };
    let distance = FfiJoint2D {
        max_limit: 7.0,
        has_break_force: 1,
        break_force: 5.0,
        has_break_torque: 1,
        break_torque: 6.0,
        ..joint(FfiJointKind2D::DISTANCE, a, b)
    };
    let spring = FfiJoint2D {
        rest_length: 2.0,
        stiffness: 50.0,
        damping: 1.5,
        ..joint(FfiJointKind2D::SPRING, a, b)
    };
    let cases = [
        (fixed, JointKind2D::Fixed),
        (
            revolute,
            JointKind2D::Revolute {
                limits: Some((-0.5, 0.5)),
                motor: Some(motor),
            },
        ),
        (
            prismatic,
            JointKind2D::Prismatic {
                axis: Vec2::Y,
                limits: Some((0.0, 2.0)),
                motor: None,
            },
        ),
        (distance, JointKind2D::Distance { max_distance: 7.0 }),
        (
            spring,
            JointKind2D::Spring {
                rest_length: 2.0,
                stiffness: 50.0,
                damping: 1.5,
            },
        ),
    ];
    enter_world(&mut world, |scope| {
        for (data, kind) in cases {
            assert_eq!(acacia_joint2d_set(entity, Some(&data)), StatusCode::Ok, "{kind:?}");
            assert_eq!(get_joint(entity), Ok(data), "{kind:?}");
            let live = scope
                .with_mut(|world| live_joint(world, entity))
                .expect("the joint stays");
            let has = |flag: u8, value: f32| (flag == 1).then_some(value);
            assert_eq!(live.kind(), &kind);
            assert_eq!(live.body_a(), Entity::from(FfiEntity(data.body_a)), "{kind:?}");
            assert_eq!(live.body_b(), Entity::from(FfiEntity(data.body_b)), "{kind:?}");
            assert_eq!(live.anchor_a(), data.anchor_a.to_glam(), "{kind:?}");
            assert_eq!(live.anchor_b(), data.anchor_b.to_glam(), "{kind:?}");
            assert_eq!(
                live.break_force(),
                has(data.has_break_force, data.break_force),
                "{kind:?}"
            );
            assert_eq!(
                live.break_torque(),
                has(data.has_break_torque, data.break_torque),
                "{kind:?}"
            );
            assert_eq!(live.enable_collision(), data.enable_collision == 1, "{kind:?}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn joint_set_keeps_the_broken_state() {
    reset_dispatch_state();
    let mut world = setup_world();
    let owner = world.spawn();
    let mut broken = distance_joint(owner, 1.0);
    acacia_physics_core::engine::break_joint(&mut broken);
    let broken = spawn_joint(&mut world, broken);
    let intact = spawn_joint(&mut world, distance_joint(owner, 1.0));
    enter_world(&mut world, |scope| {
        let mut data = get_joint(broken).expect("the joint exists");
        assert_eq!(data.broken, 1);
        data.broken = 0;
        data.max_limit = 3.0;
        assert_eq!(acacia_joint2d_set(broken, Some(&data)), StatusCode::Ok);
        assert_eq!(
            get_joint(broken).map(|joint| (joint.broken, joint.max_limit)),
            Ok((1, 3.0))
        );

        let mut data = get_joint(intact).expect("the joint exists");
        data.broken = 1;
        assert_eq!(acacia_joint2d_set(intact, Some(&data)), StatusCode::Ok);
        assert_eq!(get_joint(intact).map(|joint| joint.broken), Ok(0));
        scope.with_mut(|world| {
            assert!(live_joint(world, broken).is_some_and(|joint| joint.broken()));
            assert!(live_joint(world, intact).is_some_and(|joint| !joint.broken()));
        });
    })
    .expect("no world is bound");
}

#[test]
fn joint_set_rejects_invalid_values_and_changes_nothing() {
    reset_dispatch_state();
    let mut world = setup_world();
    let owner = world.spawn();
    let entity = spawn_joint(&mut world, distance_joint(owner, 1.0));
    let cases: [(&str, JointEdit); 25] = [
        ("joint kind", |j| j.kind = FfiJointKind2D(5)),
        ("prismatic joint axis", |j| {
            j.kind = FfiJointKind2D::PRISMATIC;
            j.axis = Vector2::ZERO;
        }),
        ("prismatic joint axis", |j| {
            j.kind = FfiJointKind2D::PRISMATIC;
            j.axis = Vector2::new(f32::NAN, 1.0);
        }),
        ("revolute joint limits flag", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_limits = 2;
        }),
        ("revolute joint limits", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_limits = 1;
            j.min_limit = f32::NAN;
        }),
        ("revolute joint limits", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_limits = 1;
            j.max_limit = f32::INFINITY;
        }),
        ("revolute joint limits minimum", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_limits = 1;
            j.min_limit = 1.0;
            j.max_limit = 0.5;
        }),
        ("prismatic joint limits minimum", |j| {
            j.kind = FfiJointKind2D::PRISMATIC;
            j.has_limits = 1;
            j.min_limit = 2.0;
            j.max_limit = 1.0;
        }),
        ("joint motor flag", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_motor = 2;
        }),
        ("joint motor target velocity", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_motor = 1;
            j.motor_target_velocity = f32::NAN;
        }),
        ("joint motor target position", |j| {
            j.kind = FfiJointKind2D::PRISMATIC;
            j.has_motor = 1;
            j.motor_target_position = f32::INFINITY;
        }),
        ("joint motor stiffness", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_motor = 1;
            j.motor_stiffness = -1.0;
        }),
        ("joint motor damping", |j| {
            j.kind = FfiJointKind2D::REVOLUTE;
            j.has_motor = 1;
            j.motor_damping = -1.0;
        }),
        ("joint motor max force", |j| {
            j.kind = FfiJointKind2D::PRISMATIC;
            j.has_motor = 1;
            j.motor_max_force = 0.0;
        }),
        ("distance joint maximum distance", |j| j.max_limit = 0.0),
        ("spring joint rest length", |j| {
            j.kind = FfiJointKind2D::SPRING;
            j.rest_length = 0.0;
        }),
        ("spring joint stiffness", |j| {
            j.kind = FfiJointKind2D::SPRING;
            j.rest_length = 1.0;
            j.stiffness = -1.0;
        }),
        ("spring joint damping", |j| {
            j.kind = FfiJointKind2D::SPRING;
            j.rest_length = 1.0;
            j.damping = f32::NAN;
        }),
        ("joint anchor a", |j| j.anchor_a = Vector2::new(0.0, f32::NAN)),
        ("joint anchor b", |j| j.anchor_b = Vector2::new(f32::INFINITY, 0.0)),
        ("joint break force flag", |j| j.has_break_force = 2),
        ("joint break force", |j| {
            j.has_break_force = 1;
            j.break_force = 0.0;
        }),
        ("joint break torque flag", |j| j.has_break_torque = 2),
        ("joint break torque", |j| {
            j.has_break_torque = 1;
            j.break_torque = -1.0;
        }),
        ("joint enable_collision", |j| j.enable_collision = 2),
    ];
    enter_world(&mut world, |scope| {
        let original = get_joint(entity).expect("the joint exists");
        let live = scope.with_mut(|world| live_joint(world, entity));
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for (name, spoil) in cases {
                let mut data = original;
                spoil(&mut data);
                assert_eq!(
                    acacia_joint2d_set(entity, Some(&data)),
                    StatusCode::InvalidArgument,
                    "{name}"
                );
                assert!(peek_last_error().starts_with(name), "{name}: {}", peek_last_error());
                assert_eq!(get_joint(entity), Ok(original), "{name}");
            }
            end_script_overlay();
            exit_deferred();
            assert!(take_commands().is_empty(), "a rejected write must not be queued");
        }
        assert_eq!(scope.with_mut(|world| live_joint(world, entity)), live);
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_exports_fail_on_an_entity_without_a_joint() {
    reset_dispatch_state();
    let mut world = setup_world();
    let bare = FfiEntity::from(world.spawn());
    let gone = spawn_joint(&mut world, Joint2D::default());
    world.despawn(Entity::from(gone));
    let data = joint(FfiJointKind2D::FIXED, FfiEntity(0), FfiEntity(0));
    enter_world(&mut world, |scope| {
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for (entity, status, error) in [
                (bare, StatusCode::ComponentNotFound, "entity has no Joint2D"),
                (gone, StatusCode::EntityDead, "entity is not alive"),
            ] {
                assert_eq!(acacia_joint2d_set(entity, Some(&data)), status);
                assert_eq!(peek_last_error(), error);
                assert_eq!(get_joint(entity), Err(status));
            }
            assert_eq!(acacia_joint2d_remove(gone), StatusCode::EntityDead);
            assert_eq!(peek_last_error(), "entity is not alive");
            end_script_overlay();
            exit_deferred();
            assert!(take_commands().is_empty(), "a failed write must not be queued");
        }
        scope.with_mut(|world| {
            assert!(live_joint(world, bare).is_none(), "scripts do not add joints");
        });
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_joint_2d_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    let owner = world.spawn();
    let entity = spawn_joint(&mut world, distance_joint(owner, 1.0));
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        let joint = FfiJoint2D {
            max_limit: 7.0,
            ..get_joint(entity).expect("the joint exists")
        };
        assert_eq!(acacia_joint2d_set(entity, Some(&joint)), StatusCode::Ok);
        assert_eq!(get_joint(entity), Ok(joint), "the script reads its own write");

        scope.with_mut(|world| {
            assert_eq!(
                live_joint(world, entity).map(|joint| joint.kind().clone()),
                Some(JointKind2D::Distance { max_distance: 1.0 }),
                "deferred 2D joint write must not touch the live world before flush"
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let live = live_joint(world, entity).expect("the joint stays");
            assert_eq!(live.kind(), &JointKind2D::Distance { max_distance: 7.0 });
            assert_eq!(live.body_a(), owner);
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_removal_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    let owner = world.spawn();
    let deferred = spawn_joint(&mut world, distance_joint(owner, 1.0));
    let immediate = spawn_joint(&mut world, distance_joint(owner, 1.0));
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_joint2d_remove(immediate), StatusCode::Ok);
        assert!(scope.with_mut(|world| live_joint(world, immediate)).is_none());

        enter_deferred();
        begin_script_overlay();
        let data = get_joint(deferred).expect("the joint exists");
        assert_eq!(acacia_joint2d_remove(deferred), StatusCode::Ok);
        assert_eq!(
            get_joint(deferred),
            Err(StatusCode::ComponentNotFound),
            "the script sees its removal"
        );
        assert_eq!(acacia_joint2d_set(deferred, Some(&data)), StatusCode::ComponentNotFound);
        assert!(scope.with_mut(|world| live_joint(world, deferred)).is_some());
        end_script_overlay();
        exit_deferred();

        scope.with_mut(flush_core_commands);
        assert!(scope.with_mut(|world| live_joint(world, deferred)).is_none());
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_2d_set_rejects_invalid_ffi_values_before_world_lookup() {
    let entity = FfiEntity(1);
    let mut joint = FfiJoint2D {
        max_limit: 7.0,
        ..joint(FfiJointKind2D::DISTANCE, FfiEntity(0), FfiEntity(0))
    };

    joint.kind = FfiJointKind2D(255);
    assert_eq!(acacia_joint2d_set(entity, Some(&joint)), StatusCode::InvalidArgument);

    joint.kind = FfiJointKind2D::PRISMATIC;
    joint.axis = Vector2::ZERO;
    assert_eq!(acacia_joint2d_set(entity, Some(&joint)), StatusCode::InvalidArgument);
}
