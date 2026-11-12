//! Collider, joint, collision-filter and scene-query entry points.
//!
//! None of these cases needs a live physics body, so the world is built with a
//! backend factory that is never invoked; the gravity setter, which does create
//! a world, is tested in `acacia-physics2d-rapier`.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_physics2d::components::{CharacterController2D, Joint2D, JointType2D};
use acacia_physics2d::ffi::colliders::{
    acacia_box_collider_2d_get, acacia_box_collider_2d_set, acacia_circle_collider_2d_set,
    acacia_collider_2d_get_type, acacia_collider_props_2d_get, acacia_collider_props_2d_set,
};
use acacia_physics2d::ffi::joints::{FfiJoint2D, acacia_joint_2d_get, acacia_joint_2d_set};
use acacia_physics2d::ffi::queries::{
    acacia_physics_2d_overlap_box, acacia_physics_2d_raycast, acacia_physics_2d_shapecast_circle,
};
use acacia_physics2d::ffi::types::{
    COLLIDER_2D_TYPE_BOX, COLLIDER_2D_TYPE_CIRCLE, FfiBVec2, FfiBoxCollider2D, FfiCircleCollider2D,
    FfiColliderProps2D, FfiPhysicsQuery2D, FfiRaycastHit2D, FfiRigidbody2D, JOINT_TYPE_2D_DISTANCE,
    JOINT_TYPE_2D_PRISMATIC,
};
use acacia_physics2d::resources::{ForceBuffer2D, PhysicsWorlds2D};
use acacia_physics2d::{
    Collider2D, ColliderProps2D, PhysicsBackend2D, PhysicsConfig2D, Rigidbody2D,
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands,
};
use acacia_scripting_core::{FfiBool, FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

use crate::written;

mod edge;

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<ColliderProps2D>("ColliderProps2D");
    world.register_component::<Joint2D>("Joint2D");
    world.register_component::<CharacterController2D>("CharacterController2D");
    world.insert_resource(ForceBuffer2D::default());
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        // No case here creates a physics world, so the factory is never called.
        std::sync::Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { unreachable!() }),
        Vec2::new(0.0, -9.81),
    ));
    world.insert_resource(PhysicsConfig2D::default());
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

fn query_2d() -> FfiPhysicsQuery2D {
    FfiPhysicsQuery2D {
        layer_mask: u32::MAX,
        trigger_mode: 0,
        has_ignore: 0,
        reserved0: 0,
        reserved1: 0,
        ignore_entity: 0,
    }
}

#[test]
fn ffi_rigidbody_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiRigidbody2D>(), 28);
    assert_eq!(std::mem::align_of::<FfiRigidbody2D>(), 4);
}

#[test]
fn ffi_collider_props_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiColliderProps2D>(), 28);
    assert_eq!(std::mem::align_of::<FfiColliderProps2D>(), 4);
}

#[test]
fn ffi_raycast_hit_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiRaycastHit2D>(), 32);
    assert_eq!(std::mem::align_of::<FfiRaycastHit2D>(), 8);
}

#[test]
fn ffi_physics_query_2d_layout() {
    assert_eq!(std::mem::size_of::<FfiPhysicsQuery2D>(), 16);
    assert_eq!(std::mem::align_of::<FfiPhysicsQuery2D>(), 8);
}

#[test]
fn ffi_bvec2_layout() {
    assert_eq!(std::mem::size_of::<FfiBVec2>(), 2);
    assert_eq!(std::mem::align_of::<FfiBVec2>(), 1);
}

#[test]
fn raycast_null_out_returns_false() {
    let zero = FfiVec2 { x: 0.0, y: 0.0 };
    let result = acacia_physics_2d_raycast(0, zero, zero, 1.0, query_2d(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
    assert_eq!(peek_last_error(), "out_hit: null pointer");
}

#[test]
fn collider_props_2d_null_arguments_report_their_name() {
    let entity = FfiEntity(1);
    assert_eq!(
        acacia_collider_props_2d_get(entity, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out: null pointer");
    assert_eq!(
        acacia_collider_props_2d_set(entity, None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
}

#[test]
fn invalid_query_2d_values_set_last_error_and_return_empty() {
    let zero = FfiVec2 { x: 0.0, y: 0.0 };
    let dir = FfiVec2 { x: 1.0, y: 0.0 };
    let mut hit = FfiRaycastHit2D {
        point: zero,
        normal: zero,
        distance: 0.0,
        _padding: 0,
        entity: 0,
    };

    acacia_scripting_core::error_buffer::acacia_clear_error();
    let mut invalid_query = query_2d();
    invalid_query.trigger_mode = 255;
    let result = acacia_physics_2d_raycast(0, zero, dir, 1.0, invalid_query, Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("invalid QueryTriggerMode2D"));

    acacia_scripting_core::error_buffer::acacia_clear_error();
    invalid_query = query_2d();
    invalid_query.trigger_mode = 3;
    let result = acacia_physics_2d_raycast(0, zero, dir, 1.0, invalid_query, Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("not supported"));

    acacia_scripting_core::error_buffer::acacia_clear_error();
    let result = acacia_physics_2d_shapecast_circle(
        0,
        zero,
        0.0,
        0.0,
        dir,
        1.0,
        query_2d(),
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("circlecast radius"));

    acacia_scripting_core::error_buffer::acacia_clear_error();
    // SAFETY: a zero-length buffer is never written.
    let count = unsafe {
        acacia_physics_2d_overlap_box(
            0,
            zero,
            0.0,
            FfiVec2 {
                x: 1.0,
                y: f32::NAN,
            },
            query_2d(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("box half extents"));
}

#[test]
fn collider_2d_set_then_get_type() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let circle = FfiCircleCollider2D { radius: 2.0 };
        assert_eq!(
            acacia_circle_collider_2d_set(e, Some(&circle)),
            StatusCode::Ok
        );
        assert_eq!(
            written(|out| acacia_collider_2d_get_type(e, out)),
            Ok(COLLIDER_2D_TYPE_CIRCLE)
        );

        // Switching to Box.
        let bx = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 0.5, y: 0.5 },
        };
        assert_eq!(acacia_box_collider_2d_set(e, Some(&bx)), StatusCode::Ok);
        assert_eq!(
            written(|out| acacia_collider_2d_get_type(e, out)),
            Ok(COLLIDER_2D_TYPE_BOX)
        );
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_2d_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let p = FfiColliderProps2D {
            collision_membership: 0x80000002,
            collision_mask: 0x80000004,
            offset: FfiVec2 { x: 1.0, y: -2.0 },
            density: 3.0,
            contact_skin: 0.05,
            is_trigger: 1,
        };
        assert_eq!(acacia_collider_props_2d_set(e, Some(&p)), StatusCode::Ok);
        let mut out = FfiColliderProps2D { density: 0.0, ..p };
        assert_eq!(
            acacia_collider_props_2d_get(e, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.offset.x, 1.0);
        assert_eq!(out.offset.y, -2.0);
        assert_eq!(out.density, 3.0);
        assert_eq!(out.collision_membership, 0x80000002);
        assert_eq!(out.collision_mask, 0x80000004);
        assert_eq!(out.contact_skin, 0.05);
        assert_eq!(out.is_trigger, 1);
    })
    .expect("no world is bound");
}

#[test]
fn deferred_box_collider_2d_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, Collider2D::Circle { radius: 1.0 }));

        enter_deferred();
        begin_script_overlay();

        let bx = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 3.0, y: 4.0 },
        };
        assert_eq!(
            acacia_box_collider_2d_set(entity, Some(&bx)),
            StatusCode::Ok
        );

        assert_eq!(
            written(|out| acacia_collider_2d_get_type(entity, out)),
            Ok(COLLIDER_2D_TYPE_BOX)
        );

        let mut out = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 0.0, y: 0.0 },
        };
        assert_eq!(
            acacia_box_collider_2d_get(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.half_extents.x, 3.0);

        scope.with_mut(|world| {
            assert!(
                matches!(
                    world.get_component::<Collider2D>(e),
                    Some(collider) if matches!(&*collider, Collider2D::Circle { .. })
                ),
                "deferred 2D collider write must not touch the live world before flush"
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(
            |world| match world.get_component::<Collider2D>(e).as_deref() {
                Some(Collider2D::Box { half_extents }) => assert_eq!(half_extents.x, 3.0),
                other => panic!("expected flushed 2D box collider, got {other:?}"),
            },
        );

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_collider_filter_2d_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, ColliderProps2D::default()));

        enter_deferred();
        begin_script_overlay();

        let layers = FfiColliderProps2D {
            collision_membership: 0x10,
            collision_mask: 0x20,
            offset: FfiVec2 { x: 0.0, y: 0.0 },
            density: 1.0,
            contact_skin: 0.0,
            is_trigger: 0,
        };
        assert_eq!(
            acacia_collider_props_2d_set(entity, Some(&layers)),
            StatusCode::Ok
        );

        let mut out = FfiColliderProps2D {
            collision_membership: 0,
            ..layers
        };
        assert_eq!(
            acacia_collider_props_2d_get(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.collision_membership, 0x10);
        assert_eq!(out.collision_mask, 0x20);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<ColliderProps2D>(e)
                    .unwrap()
                    .filter
                    .membership,
                1
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<ColliderProps2D>(e)
                    .unwrap()
                    .filter
                    .membership,
                0x10
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn deferred_joint_2d_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(
                e,
                Joint2D {
                    body_a: e,
                    body_b: Entity::from(FfiEntity(0)),
                    joint_type: JointType2D::Distance { max_distance: 1.0 },
                    anchor_a: Vec2::ZERO,
                    anchor_b: Vec2::ZERO,
                    break_force: None,
                    break_torque: None,
                    enable_collision: false,
                    broken: false,
                },
            );
        });

        enter_deferred();
        begin_script_overlay();

        let joint = FfiJoint2D {
            connected_entity: 0,
            joint_type: JOINT_TYPE_2D_DISTANCE,
            anchor_a_x: 0.0,
            anchor_a_y: 0.0,
            anchor_b_x: 0.0,
            anchor_b_y: 0.0,
            axis_x: 1.0,
            axis_y: 0.0,
            min_limit: 0.0,
            max_limit: 7.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
            break_force: f32::MAX,
            break_torque: f32::MAX,
            enable_collision: 0,
            has_limits: 0,
            has_motor: 0,
        };
        assert_eq!(acacia_joint_2d_set(entity, Some(&joint)), StatusCode::Ok);

        let mut out = FfiJoint2D {
            max_limit: 0.0,
            ..joint
        };
        assert_eq!(
            acacia_joint_2d_get(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out.max_limit, 7.0);

        scope.with_mut(|world| match world.get_component::<Joint2D>(e).as_deref() {
            Some(Joint2D {
                joint_type: JointType2D::Distance { max_distance },
                ..
            }) => assert_eq!(*max_distance, 1.0),
            other => panic!("expected live 2D distance joint before flush, got {other:?}"),
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| match world.get_component::<Joint2D>(e).as_deref() {
            Some(Joint2D {
                joint_type: JointType2D::Distance { max_distance },
                body_a,
                ..
            }) => {
                assert_eq!(*max_distance, 7.0);
                assert_eq!(*body_a, e);
            }
            other => panic!("expected flushed 2D distance joint, got {other:?}"),
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn joint_2d_set_rejects_invalid_ffi_values_before_world_lookup() {
    let entity = FfiEntity(1);
    let mut joint = FfiJoint2D {
        connected_entity: 0,
        joint_type: JOINT_TYPE_2D_DISTANCE,
        anchor_a_x: 0.0,
        anchor_a_y: 0.0,
        anchor_b_x: 0.0,
        anchor_b_y: 0.0,
        axis_x: 1.0,
        axis_y: 0.0,
        min_limit: 0.0,
        max_limit: 7.0,
        stiffness: 0.0,
        damping: 0.0,
        max_force: f32::MAX,
        break_force: f32::MAX,
        break_torque: f32::MAX,
        enable_collision: 0,
        has_limits: 0,
        has_motor: 0,
    };

    joint.joint_type = 255;
    assert_eq!(
        acacia_joint_2d_set(entity, Some(&joint)),
        StatusCode::InvalidArgument
    );

    joint.joint_type = JOINT_TYPE_2D_PRISMATIC;
    joint.axis_x = 0.0;
    joint.axis_y = 0.0;
    assert_eq!(
        acacia_joint_2d_set(entity, Some(&joint)),
        StatusCode::InvalidArgument
    );
}
