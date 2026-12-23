//! The 2D gravity FFI case, which needs a live physics world.
//!
//! `acacia_physics2d_set_gravity` creates world 0 on demand and therefore
//! mints a backend, so this case builds its world over the Rapier backend. The
//! backend is a dev-dependency of this crate only, so acacia-physics2d itself
//! still never depends on its backend.

use acacia_core::{BodyType, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_physics2d::components::WorldId2D;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_physics2d::{Collider2D, ColliderProps2D, PhysicsBackend2D, PhysicsSettings2D, Rigidbody2D};
use acacia_physics2d_ffi::ffi_types::{
    FfiPhysicsQuery2DFfi as FfiPhysicsQuery2D, FfiQueryShape2DFfi as FfiQueryShape2D,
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
use glam::Vec2;

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        std::sync::Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { Box::new(RapierBackend2D::new()) }),
        Vec2::new(0.0, -9.81),
    ));
    world.insert_resource(PhysicsSettings2D::default());
    world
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

fn gravity(world_id: u32) -> Result<Vec2, StatusCode> {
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
        assert_eq!(gravity(0), Ok(Vec2::new(0.0, -1.0)));
        assert_eq!(gravity(7), Ok(Vec2::new(0.0, -2.0)));
        assert_eq!(gravity(8), Err(StatusCode::ComponentNotFound));
        end_script_overlay();
        assert_eq!(gravity(0), Ok(PhysicsSettings2D::default().gravity));
        assert_eq!(gravity(7), Err(StatusCode::ComponentNotFound));
        exit_deferred();

        scope.with_mut(|world| {
            assert!(!world.resource::<PhysicsWorlds2D>().contains(WorldId2D(7)));
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
            assert_eq!(world.resource::<PhysicsSettings2D>().gravity, Vec2::new(0.0, -1.0));
        });
        assert_eq!(gravity(0), Ok(Vec2::new(0.0, -1.0)));
        assert_eq!(gravity(7), Ok(Vec2::new(0.0, -2.0)));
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
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        let circle = Collider2D::circle(1.0);
        let trigger_props = ColliderProps2D {
            is_trigger: true,
            ..Default::default()
        };
        pw.sync_entity(solid, &static_rb, Vec2::new(3.0, 0.0), 0.0, Some(&circle), None);
        pw.sync_entity(
            trigger,
            &static_rb,
            Vec2::new(7.0, 0.0),
            0.0,
            Some(&circle),
            Some(&trigger_props),
        );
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
            point: Vec2::ZERO,
            normal: Vec2::ZERO,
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
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        pw.sync_entity(
            wall,
            &static_rb,
            Vec2::new(5.0, 0.0),
            0.0,
            Some(&Collider2D::rect(Vec2::new(1.0, 2.0))),
            None,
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
        let circle = FfiQueryShape2D {
            kind: 0,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.0,
        };
        let bx = FfiQueryShape2D {
            kind: 1,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.5,
        };
        let capsule = FfiQueryShape2D {
            kind: 2,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.25,
        };

        for shape in [circle, bx, capsule] {
            let mut hit = FfiRaycastHit2D {
                point: Vec2::ZERO,
                normal: Vec2::ZERO,
                distance: 0.0,
                _padding: 0,
                entity: 0,
            };
            let did_hit = acacia_physics2d_shapecast(
                0,
                shape,
                FfiVec2 { x: 0.0, y: 0.0 },
                0.0,
                FfiVec2 { x: 1.0, y: 0.0 },
                10.0,
                query,
                Out::from(&mut hit),
            );
            assert_eq!(did_hit, FfiBool::TRUE);
            assert_eq!(Entity::from(FfiEntity(hit.entity)), wall);

            let mut push = FfiVec2 { x: 0.0, y: 0.0 };
            assert_eq!(
                acacia_physics2d_depenetration(
                    0,
                    shape,
                    FfiVec2 { x: 4.5, y: 0.0 },
                    0.0,
                    0.01,
                    query,
                    Out::from(&mut push),
                ),
                StatusCode::Ok
            );
            assert!(push.x < -0.5, "expected negative X depenetration push, got {push:?}");
        }

        let bad_shape = FfiQueryShape2D {
            kind: 9,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.5,
        };
        let mut push = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            acacia_physics2d_depenetration(
                0,
                bad_shape,
                FfiVec2 { x: 4.5, y: 0.0 },
                0.0,
                0.01,
                query,
                Out::from(&mut push),
            ),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn query_2d_boxcast_orders_half_extents_before_angle() {
    let mut world = setup_world();
    let wall = Entity::new(30, 1);
    {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        pw.sync_entity(
            wall,
            &static_rb,
            Vec2::new(5.0, 0.0),
            0.0,
            Some(&Collider2D::rect(Vec2::new(1.0, 2.0))),
            None,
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
            point: Vec2::ZERO,
            normal: Vec2::ZERO,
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
            point: Vec2::ZERO,
            normal: Vec2::ZERO,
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
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        let pw = worlds.get_or_default(WorldId2D(0));
        let static_rb = Rigidbody2D::default().with_body_type(BodyType::Static);
        pw.sync_entity(
            target,
            &static_rb,
            Vec2::new(1.5, 0.0),
            0.0,
            Some(&Collider2D::circle(0.25)),
            None,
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
