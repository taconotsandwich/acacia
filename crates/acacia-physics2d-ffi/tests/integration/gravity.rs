//! The 2D gravity FFI case, which needs a live physics world.
//!
//! `acacia_physics2d_set_gravity` creates world 0 on demand and therefore
//! mints a backend, so this case builds its world over the Rapier backend. The
//! backend is a dev-dependency of this crate only, so acacia-physics2d itself
//! still never depends on its backend.

use acacia_core::engine::EntityBits;
use acacia_core::{BodyType, Entity, Vector2};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_physics2d::components::WorldId2D;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_physics2d::{Collider2D, ColliderShape2D, PhysicsBackend2D, PhysicsSettings2D, Rigidbody2D};
use acacia_physics2d_ffi::ffi_types::{
    FfiColliderShape2D, FfiColliderShapeKind2D, FfiPhysicsQuery2DFfi as FfiPhysicsQuery2D,
    FfiRaycastHit2DFfi as FfiRaycastHit2D,
};
use acacia_physics2d_ffi::gravity::{acacia_physics2d_get_gravity, acacia_physics2d_set_gravity};
use acacia_physics2d_ffi::queries::{
    acacia_physics2d_boxcast, acacia_physics2d_depenetration, acacia_physics2d_overlap_box,
    acacia_physics2d_point_inside, acacia_physics2d_raycast, acacia_physics2d_shapecast,
};
use acacia_physics2d_rapier::RapierBackend2D;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiBool, FfiEntity, FfiVec2, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        std::sync::Arc::new(|_gravity: Vector2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
        Vector2::new(0.0, -9.81),
    ));
    world.insert_resource(PhysicsSettings2D::default());
    world
}

fn circle(radius: f32) -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::circle(radius))
        .unwrap()
}

fn rect(half_extents: Vector2) -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::box_shape(half_extents))
        .unwrap()
}

/// A shape of `kind` with every scalar field zero.
fn shape(kind: FfiColliderShapeKind2D) -> FfiColliderShape2D {
    FfiColliderShape2D {
        kind,
        pad0: 0,
        pad1: 0,
        pad2: 0,
        radius: 0.0,
        half_height: 0.0,
        half_extents: Vector2::ZERO,
    }
}

#[test]
fn gravity_get_set_default_world() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let new_gravity = FfiVec2 { x: 0.0, y: -42.0 };
        assert_eq!(acacia_physics2d_set_gravity(0, Some(&new_gravity)), StatusCode::Ok);
        let mut out = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(acacia_physics2d_get_gravity(0, Out::from(&mut out)), StatusCode::Ok);
        assert_eq!(out.y, -42.0);
    })
    .expect("no world is bound");
}

fn gravity(world_id: u32) -> Result<Vector2, StatusCode> {
    let mut out = FfiVec2 {
        x: f32::NAN,
        y: f32::NAN,
    };
    match acacia_physics2d_get_gravity(world_id, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out.into()),
        status => Err(status),
    }
}

#[test]
fn gravity_of_a_world_that_was_not_created_is_an_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        assert_eq!(gravity(0), Ok(PhysicsSettings2D::default().gravity));
        assert_eq!(gravity(7), Err(StatusCode::ComponentNotFound));
        assert_eq!(
            peek_last_error(),
            "physics world not initialized for the given world id"
        );
    })
    .expect("no world is bound");
}

#[test]
fn gravity_set_by_a_worker_reads_back_and_lands_at_the_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        for (world_id, y) in [(0, -1.0), (7, -2.0)] {
            assert_eq!(
                acacia_physics2d_set_gravity(world_id, Some(&FfiVec2 { x: 0.0, y })),
                StatusCode::Ok
            );
        }
        assert_eq!(gravity(0), Ok(Vector2::new(0.0, -1.0)));
        assert_eq!(gravity(7), Ok(Vector2::new(0.0, -2.0)));
        assert_eq!(gravity(8), Err(StatusCode::ComponentNotFound));
        end_script_overlay();
        assert_eq!(gravity(0), Ok(PhysicsSettings2D::default().gravity));
        assert_eq!(gravity(7), Err(StatusCode::ComponentNotFound));
        exit_deferred();

        scope.with_mut(|world| {
            assert!(!world.resource::<PhysicsWorlds2D>().contains(WorldId2D(7)));
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            assert_eq!(world.resource::<PhysicsSettings2D>().gravity, Vector2::new(0.0, -1.0));
        });
        assert_eq!(gravity(0), Ok(Vector2::new(0.0, -1.0)));
        assert_eq!(gravity(7), Ok(Vector2::new(0.0, -2.0)));
    })
    .expect("no world is bound");
}

#[test]
fn setting_gravity_fails_without_the_physics_worlds() {
    let mut world = World::new();
    world.insert_resource(PhysicsSettings2D::default());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_physics2d_set_gravity(0, Some(&FfiVec2 { x: 0.0, y: -1.0 })),
            StatusCode::InternalError
        );
        assert_eq!(peek_last_error(), "PhysicsWorlds2D resource not found");
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<PhysicsSettings2D>().gravity,
                PhysicsSettings2D::default().gravity,
                "a failed write must change nothing"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn query_2d_trigger_mode_only_hits_trigger_and_skips_solid() {
    let mut world = setup_world();
    let solid = Entity::new(10, 1);
    let trigger = Entity::new(11, 1);
    {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        let solid_circle = circle(1.0);
        let trigger_circle = circle(1.0).with_is_trigger(true);
        pw.sync_entity(solid, &static_rb, Vector2::new(3.0, 0.0), 0.0, Some(&solid_circle));
        pw.sync_entity(trigger, &static_rb, Vector2::new(7.0, 0.0), 0.0, Some(&trigger_circle));
        pw.step(1.0 / 60.0);
    }

    enter_world(&mut world, |_| {
        let query = FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 3,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        };
        let mut hit = FfiRaycastHit2D {
            point: Vector2::ZERO,
            normal: Vector2::ZERO,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };
        let did_hit = acacia_physics2d_raycast(
            0,
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.0 },
            20.0,
            query,
            Out::from(&mut hit),
        );
        assert_eq!(did_hit, FfiBool::TRUE);
        assert_eq!(Entity::from(FfiEntity(hit.entity)), trigger);

        let mut buf = [FfiEntity(0); 4];
        // SAFETY: `buf` has 4 writable slots.
        let solid_count =
            unsafe { acacia_physics2d_point_inside(0, FfiVec2 { x: 3.0, y: 0.0 }, query, buf.as_mut_ptr(), 4) };
        assert_eq!(solid_count, 0);

        // SAFETY: `buf` has 4 writable slots.
        let trigger_count =
            unsafe { acacia_physics2d_point_inside(0, FfiVec2 { x: 7.0, y: 0.0 }, query, buf.as_mut_ptr(), 4) };
        assert_eq!(trigger_count, 1);
        assert_eq!(Entity::from(buf[0]), trigger);
    })
    .expect("no world is bound");
}

#[test]
fn query_2d_shapecast_and_depenetration_hit_and_push_all_shapes() {
    let mut world = setup_world();
    let wall = Entity::new(20, 1);
    {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        pw.sync_entity(
            wall,
            &static_rb,
            Vector2::new(5.0, 0.0),
            0.0,
            Some(&rect(Vector2::new(1.0, 2.0))),
        );
        pw.step(1.0 / 60.0);
    }

    enter_world(&mut world, |_| {
        let query = FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 1,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        };
        let square = [
            Vector2::new(-0.5, -0.5),
            Vector2::new(0.5, -0.5),
            Vector2::new(0.5, 0.5),
            Vector2::new(-0.5, 0.5),
        ];
        let vertical_edge = [Vector2::new(0.0, -1.0), Vector2::new(0.0, 1.0)];
        // The wall spans x 4..6 and y -2..2. Each shape starts where its
        // shortest way out of the wall is at least 0.75 through the x = 4 face.
        let cases: [(FfiColliderShape2D, &[Vector2], f32); 5] = [
            (
                FfiColliderShape2D {
                    radius: 0.5,
                    ..shape(FfiColliderShapeKind2D::CIRCLE)
                },
                &[],
                4.5,
            ),
            (
                FfiColliderShape2D {
                    half_extents: Vector2::splat(0.5),
                    ..shape(FfiColliderShapeKind2D::BOX)
                },
                &[],
                4.5,
            ),
            (
                FfiColliderShape2D {
                    half_height: 0.5,
                    radius: 0.25,
                    ..shape(FfiColliderShapeKind2D::CAPSULE)
                },
                &[],
                4.5,
            ),
            (shape(FfiColliderShapeKind2D::POLYGON), &square, 4.5),
            (shape(FfiColliderShapeKind2D::EDGE), &vertical_edge, 4.75),
        ];

        for (data, points, push_from) in cases {
            let count = i32::try_from(points.len()).expect("the points fit an i32 count");
            let mut hit = FfiRaycastHit2D {
                point: Vector2::ZERO,
                normal: Vector2::ZERO,
                distance: 0.0,
                _padding: 0,
                entity: 0,
            };
            // SAFETY: `points` holds `count` values.
            let did_hit = unsafe {
                acacia_physics2d_shapecast(
                    0,
                    Some(&data),
                    points.as_ptr(),
                    count,
                    FfiVec2 { x: 0.0, y: 0.0 },
                    0.0,
                    FfiVec2 { x: 1.0, y: 0.0 },
                    10.0,
                    query,
                    Out::from(&mut hit),
                )
            };
            assert_eq!(did_hit, FfiBool::TRUE, "{data:?}");
            assert_eq!(Entity::from(FfiEntity(hit.entity)), wall, "{data:?}");

            let mut push = FfiVec2 { x: 0.0, y: 0.0 };
            // SAFETY: `points` holds `count` values.
            let status = unsafe {
                acacia_physics2d_depenetration(
                    0,
                    Some(&data),
                    points.as_ptr(),
                    count,
                    FfiVec2 { x: push_from, y: 0.0 },
                    0.0,
                    0.01,
                    query,
                    Out::from(&mut push),
                )
            };
            assert_eq!(status, StatusCode::Ok, "{data:?}");
            assert!(
                push.x < -0.5,
                "{data:?}: expected negative X depenetration push, got {push:?}"
            );
        }

        let bad_shape = FfiColliderShape2D {
            half_extents: Vector2::splat(0.5),
            ..shape(FfiColliderShapeKind2D(9))
        };
        let mut hit = FfiRaycastHit2D {
            point: Vector2::ZERO,
            normal: Vector2::ZERO,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };
        // SAFETY: a zero count reads no point.
        let did_hit = unsafe {
            acacia_physics2d_shapecast(
                0,
                Some(&bad_shape),
                std::ptr::null(),
                0,
                FfiVec2 { x: 0.0, y: 0.0 },
                0.0,
                FfiVec2 { x: 1.0, y: 0.0 },
                10.0,
                query,
                Out::from(&mut hit),
            )
        };
        assert_eq!(did_hit, FfiBool::FALSE);
        assert!(peek_last_error().starts_with("collider shape kind"));
        let mut push = FfiVec2 { x: 0.0, y: 0.0 };
        // SAFETY: a zero count reads no point.
        let status = unsafe {
            acacia_physics2d_depenetration(
                0,
                Some(&bad_shape),
                std::ptr::null(),
                0,
                FfiVec2 { x: 4.5, y: 0.0 },
                0.0,
                0.01,
                query,
                Out::from(&mut push),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        // SAFETY: a null shape is refused before `points` is read.
        let status = unsafe {
            acacia_physics2d_depenetration(
                0,
                None,
                std::ptr::null(),
                0,
                FfiVec2 { x: 4.5, y: 0.0 },
                0.0,
                0.01,
                query,
                Out::from(&mut push),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "shape: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn query_2d_boxcast_orders_half_extents_before_angle() {
    let mut world = setup_world();
    let wall = Entity::new(30, 1);
    {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        pw.sync_entity(
            wall,
            &static_rb,
            Vector2::new(5.0, 0.0),
            0.0,
            Some(&rect(Vector2::new(1.0, 2.0))),
        );
        pw.step(1.0 / 60.0);
    }

    enter_world(&mut world, |_| {
        let query = FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 1,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        };
        let mut unrotated_hit = FfiRaycastHit2D {
            point: Vector2::ZERO,
            normal: Vector2::ZERO,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };
        let did_hit_unrotated = acacia_physics2d_boxcast(
            0,
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.25 },
            0.0,
            FfiVec2 { x: 1.0, y: 0.0 },
            10.0,
            query,
            Out::from(&mut unrotated_hit),
        );
        assert_eq!(did_hit_unrotated, FfiBool::TRUE);
        assert_eq!(Entity::from(FfiEntity(unrotated_hit.entity)), wall);

        let mut rotated_hit = FfiRaycastHit2D {
            point: Vector2::ZERO,
            normal: Vector2::ZERO,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };
        let did_hit_rotated = acacia_physics2d_boxcast(
            0,
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.25 },
            std::f32::consts::FRAC_PI_2,
            FfiVec2 { x: 1.0, y: 0.0 },
            10.0,
            query,
            Out::from(&mut rotated_hit),
        );
        assert_eq!(did_hit_rotated, FfiBool::TRUE);
        assert_eq!(Entity::from(FfiEntity(rotated_hit.entity)), wall);
        let delta = rotated_hit.distance - unrotated_hit.distance;
        assert!(
            (delta - 0.75).abs() < 1e-3,
            "rotating (1.0, 0.25) half-extents by pi/2 should lengthen hit distance by 0.75, got {delta}"
        );
    })
    .expect("no world is bound");
}

#[test]
fn query_2d_overlap_box_orders_half_extents_before_angle() {
    let mut world = setup_world();
    let target = Entity::new(31, 1);
    {
        let mut worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        pw.sync_entity(target, &static_rb, Vector2::new(1.5, 0.0), 0.0, Some(&circle(0.25)));
        pw.step(1.0 / 60.0);
    }

    enter_world(&mut world, |_| {
        let query = FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 1,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        };
        let mut buf = [FfiEntity(0); 4];
        // SAFETY: `buf` has 4 writable slots.
        let unrotated = unsafe {
            acacia_physics2d_overlap_box(
                0,
                FfiVec2 { x: 0.0, y: 0.0 },
                FfiVec2 { x: 2.0, y: 0.25 },
                0.0,
                query,
                buf.as_mut_ptr(),
                4,
            )
        };
        assert_eq!(unrotated, 1);
        assert_eq!(Entity::from(buf[0]), target);

        // SAFETY: `buf` has 4 writable slots.
        let rotated = unsafe {
            acacia_physics2d_overlap_box(
                0,
                FfiVec2 { x: 0.0, y: 0.0 },
                FfiVec2 { x: 2.0, y: 0.25 },
                std::f32::consts::FRAC_PI_2,
                query,
                buf.as_mut_ptr(),
                4,
            )
        };
        assert_eq!(rotated, 0);
    })
    .expect("no world is bound");
}
