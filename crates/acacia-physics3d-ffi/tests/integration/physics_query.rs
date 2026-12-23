use acacia_ecs::WorldTransform3D;
use acacia_ecs::world::World;
use acacia_physics3d::{Collider3D, ColliderProps3D, PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_ffi::ffi_types::{
    FfiPhysicsQueryFfi as FfiPhysicsQuery, FfiQueryShape3DFfi as FfiQueryShape3D, FfiRaycastHitFfi as FfiRaycastHit,
};
use acacia_physics3d_ffi::physics_query::{
    acacia_physics3d_boxcast, acacia_physics3d_capsulecast, acacia_physics3d_depenetration,
    acacia_physics3d_get_gravity, acacia_physics3d_overlap_box, acacia_physics3d_overlap_capsule,
    acacia_physics3d_overlap_sphere, acacia_physics3d_point_inside, acacia_physics3d_raycast,
    acacia_physics3d_raycast_all, acacia_physics3d_set_gravity, acacia_physics3d_shapecast,
    acacia_physics3d_spherecast,
};
use acacia_physics3d_rapier::RapierBackend3D;

use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiBool, FfiEntity, FfiQuat, FfiVec3, StatusCode};
use glam::{Quat, Vec3};

fn origin() -> FfiVec3 {
    FfiVec3 { x: 0.0, y: 0.0, z: 0.0 }
}

fn direction() -> FfiVec3 {
    FfiVec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    }
}

fn rotation() -> FfiQuat {
    Quat::IDENTITY.into()
}

/// A hit no query in a world without physics writes.
fn blank_hit() -> FfiRaycastHit {
    FfiRaycastHit {
        point: Vec3::ZERO,
        normal: Vec3::ZERO,
        distance: 0.0,
        entity: 0,
    }
}

fn query() -> FfiPhysicsQuery {
    FfiPhysicsQuery {
        layer_mask: u32::MAX,
        trigger_mode: 0,
        hit_backfaces: 0,
        has_ignore: 0,
        reserved: 0,
        ignore_entity: 0,
    }
}

#[test]
fn raycast_without_physics_world_returns_false() {
    let mut hit = blank_hit();
    let result = acacia_physics3d_raycast(origin(), direction(), 100.0, query(), Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn raycast_null_out_returns_false() {
    acacia_scripting_core::error_buffer::acacia_error_clear();
    let result = acacia_physics3d_raycast(origin(), direction(), 100.0, query(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
    assert_eq!(peek_last_error(), "out_hit: null pointer");
}

#[test]
fn invalid_query_values_set_last_error_and_return_empty() {
    let mut hit = blank_hit();

    acacia_scripting_core::error_buffer::acacia_error_clear();
    let mut invalid_query = query();
    invalid_query.trigger_mode = 255;
    let result = acacia_physics3d_raycast(origin(), direction(), 100.0, invalid_query, Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("invalid QueryTriggerMode"));

    acacia_scripting_core::error_buffer::acacia_error_clear();
    let result = acacia_physics3d_spherecast(origin(), 0.0, direction(), 100.0, query(), Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
    assert!(peek_last_error().contains("spherecast radius"));

    acacia_scripting_core::error_buffer::acacia_error_clear();
    // SAFETY: the length is zero, so the null buffer is never written.
    let count = unsafe {
        acacia_physics3d_overlap_box(
            origin(),
            FfiVec3 {
                x: 1.0,
                y: f32::NAN,
                z: 1.0,
            },
            rotation(),
            query(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("box half extents"));
}

#[test]
fn raycast_all_without_physics_world_returns_zero() {
    let mut buf = [FfiRaycastHit {
        point: Vec3::ZERO,
        normal: Vec3::ZERO,
        distance: 0.0,
        entity: 0,
    }; 8];
    // SAFETY: `buf` holds `buf.len()` writable hits.
    let count = unsafe {
        acacia_physics3d_raycast_all(
            origin(),
            direction(),
            100.0,
            query(),
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    assert_eq!(count, 0);
}

#[test]
fn raycast_all_null_buf_returns_zero() {
    acacia_scripting_core::error_buffer::acacia_error_clear();
    // SAFETY: the buffer is null, which the export refuses before writing.
    let count = unsafe { acacia_physics3d_raycast_all(origin(), direction(), 100.0, query(), std::ptr::null_mut(), 8) };
    assert_eq!(count, 0);
    assert_eq!(peek_last_error(), "out_buf: null pointer with length 8");
}

#[test]
fn overlap_sphere_without_physics_world_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe { acacia_physics3d_overlap_sphere(origin(), 5.0, query(), buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(count, 0);
}

#[test]
fn overlap_sphere_null_buf_returns_zero() {
    // SAFETY: the buffer is null, which the export refuses before writing.
    let count = unsafe { acacia_physics3d_overlap_sphere(origin(), 5.0, query(), std::ptr::null_mut(), 8) };
    assert_eq!(count, 0);
}

#[test]
fn point_inside_without_physics_world_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe { acacia_physics3d_point_inside(origin(), query(), buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(count, 0);
}

#[test]
fn point_inside_null_buf_returns_zero() {
    // SAFETY: the buffer is null, which the export refuses before writing.
    let count = unsafe { acacia_physics3d_point_inside(origin(), query(), std::ptr::null_mut(), 8) };
    assert_eq!(count, 0);
}

#[test]
fn get_gravity_reads_configured_gravity() {
    let mut world = World::new();
    let config = PhysicsSettings3D {
        gravity: Vec3::new(1.0, -9.81, 2.0),
        ..PhysicsSettings3D::default()
    };
    world.insert_resource(config);
    enter_world(&mut world, |_| {
        let mut out = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(acacia_physics3d_get_gravity(Out::from(&mut out)), StatusCode::Ok);
        assert_eq!(Vec3::from(out), Vec3::new(1.0, -9.81, 2.0));
    })
    .expect("no world is bound");
}

#[test]
fn set_gravity_updates_configured_gravity() {
    let mut world = World::new();
    world.insert_resource(PhysicsSettings3D::default());
    enter_world(&mut world, |_| {
        let new_gravity = FfiVec3 {
            x: 0.5,
            y: -20.0,
            z: 1.5,
        };
        assert_eq!(acacia_physics3d_set_gravity(Some(&new_gravity)), StatusCode::Ok);
        let mut out = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(acacia_physics3d_get_gravity(Out::from(&mut out)), StatusCode::Ok);
        assert_eq!(Vec3::from(out), Vec3::new(0.5, -20.0, 1.5));
    })
    .expect("no world is bound");
}

#[test]
fn gravity_set_by_a_worker_reads_back_and_lands_at_the_flush() {
    let mut world = World::new();
    let initial = Vec3::new(0.0, -9.81, 0.0);
    world.insert_resource(PhysicsSettings3D {
        gravity: initial,
        ..Default::default()
    });
    let gravity = || {
        let mut out = FfiVec3::from(Vec3::NAN);
        assert_eq!(acacia_physics3d_get_gravity(Out::from(&mut out)), StatusCode::Ok);
        Vec3::from(out)
    };
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_physics3d_set_gravity(Some(&FfiVec3::from(Vec3::X))),
            StatusCode::Ok
        );
        assert_eq!(gravity(), Vec3::X);
        end_script_overlay();
        assert_eq!(gravity(), initial);
        exit_deferred();

        scope.with_mut(|world| {
            assert_eq!(flush_core_commands(world), StatusCode::Ok);
        });
        assert_eq!(gravity(), Vec3::X);
    })
    .expect("no world is bound");
}

#[test]
fn gravity_fails_without_the_settings() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        let mut out = FfiVec3::from(Vec3::ZERO);
        assert_eq!(
            acacia_physics3d_get_gravity(Out::from(&mut out)),
            StatusCode::InternalError
        );
        assert_eq!(peek_last_error(), "PhysicsSettings3D resource not found");
        assert_eq!(
            acacia_physics3d_set_gravity(Some(&FfiVec3::from(Vec3::X))),
            StatusCode::InternalError
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_gravity_null_pointer_returns_invalid_argument() {
    let mut world = World::new();
    let initial = Vec3::new(0.0, -9.81, 0.0);
    world.insert_resource(PhysicsSettings3D {
        gravity: initial,
        ..PhysicsSettings3D::default()
    });
    enter_world(&mut world, |_| {
        assert_eq!(acacia_physics3d_set_gravity(None), StatusCode::InvalidArgument);
        let err = peek_last_error();
        assert!(err.starts_with("gravity:"), "unexpected error message: {err}");
        let mut out = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(acacia_physics3d_get_gravity(Out::from(&mut out)), StatusCode::Ok);
        assert_eq!(Vec3::from(out), initial);
    })
    .expect("no world is bound");
}

#[test]
fn raycast_trigger_mode_collide_and_capsulecast_pose_hit_expected_targets() {
    let mut world = World::new();
    let config = PhysicsSettings3D {
        queries_hit_triggers: false,
        ..PhysicsSettings3D::default()
    };
    world.insert_resource(config.clone());
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));

    enter_world(&mut world, |scope| {
        let trigger_entity = acacia_entity_create();
        let center_target = acacia_entity_create();
        let horiz_target = acacia_entity_create();

        scope.with_mut(|world| {
            let static_rb = Rigidbody3D::default().with_body_type(acacia_core::BodyType::Static);
            let trigger_props = ColliderProps3D {
                is_trigger: true,
                ..ColliderProps3D::default()
            };
            let solid_props = ColliderProps3D::default();

            let pw = world.resource_mut::<PhysicsWorld3D>();
            pw.sync_entity(
                acacia_core::Entity::from(trigger_entity),
                &static_rb,
                &acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, -5.0, 0.0), Quat::IDENTITY, Vec3::ONE),
                Some(&Collider3D::sphere(0.5)),
                Some(&trigger_props),
                &config,
            );
            pw.sync_entity(
                acacia_core::Entity::from(center_target),
                &static_rb,
                &acacia_ecs::engine::world_transform_3d(Vec3::new(2.0, 1.0, 2.0), Quat::IDENTITY, Vec3::ONE),
                Some(&Collider3D::sphere(0.5)),
                Some(&solid_props),
                &config,
            );
            pw.sync_entity(
                acacia_core::Entity::from(horiz_target),
                &static_rb,
                &acacia_ecs::engine::world_transform_3d(Vec3::new(1.0, 20.0, 2.0), Quat::IDENTITY, Vec3::ONE),
                Some(&Collider3D::sphere(0.25)),
                Some(&solid_props),
                &config,
            );
            pw.step(&config);
        });

        let mut hit = blank_hit();
        let mut collide_query = query();
        collide_query.trigger_mode = 2;
        let hit_trigger = acacia_physics3d_raycast(origin(), direction(), 10.0, collide_query, Out::from(&mut hit));
        assert_eq!(hit_trigger, FfiBool::TRUE);
        assert_eq!(hit.entity, trigger_entity.0);

        let mut center_hit = blank_hit();
        let hit_center = acacia_physics3d_capsulecast(
            FfiVec3 { x: 2.0, y: 1.0, z: 0.0 },
            1.0,
            0.25,
            rotation(),
            FfiVec3 { x: 0.0, y: 0.0, z: 1.0 },
            5.0,
            query(),
            Out::from(&mut center_hit),
        );
        assert_eq!(hit_center, FfiBool::TRUE);
        assert_eq!(center_hit.entity, center_target.0);

        let mut horiz_hit = blank_hit();
        let horiz_rot: FfiQuat = Quat::from_rotation_arc(Vec3::Y, Vec3::X).into();
        let hit_horiz = acacia_physics3d_capsulecast(
            FfiVec3 {
                x: 0.0,
                y: 20.0,
                z: 0.0,
            },
            1.0,
            0.25,
            horiz_rot,
            FfiVec3 { x: 0.0, y: 0.0, z: 1.0 },
            5.0,
            query(),
            Out::from(&mut horiz_hit),
        );
        assert_eq!(hit_horiz, FfiBool::TRUE);
        assert_eq!(horiz_hit.entity, horiz_target.0);

        let mut overlap_buf = [FfiEntity(0); 8];
        // SAFETY: `overlap_buf` holds 8 writable entities.
        let overlap_count = unsafe {
            acacia_physics3d_overlap_capsule(
                FfiVec3 {
                    x: 0.0,
                    y: 20.0,
                    z: 2.0,
                },
                1.0,
                0.25,
                horiz_rot,
                query(),
                overlap_buf.as_mut_ptr(),
                overlap_buf.len() as i32,
            )
        };
        assert_eq!(overlap_count, 1);
        assert_eq!(overlap_buf[0], horiz_target);
    })
    .expect("no world is bound");
}

#[test]
fn point_inside_invalid_query_sets_last_error_and_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    acacia_scripting_core::error_buffer::acacia_error_clear();
    let mut invalid_query = query();
    invalid_query.trigger_mode = 255;
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe { acacia_physics3d_point_inside(origin(), invalid_query, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("invalid QueryTriggerMode"));
}

#[test]
fn point_inside_non_finite_point_sets_last_error_and_returns_zero() {
    let mut buf = [FfiEntity(0); 8];
    acacia_scripting_core::error_buffer::acacia_error_clear();
    let bad_point = FfiVec3 {
        x: f32::NAN,
        y: 0.0,
        z: 0.0,
    };
    // SAFETY: `buf` holds `buf.len()` writable entities.
    let count = unsafe { acacia_physics3d_point_inside(bad_point, query(), buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(count, 0);
    assert!(peek_last_error().contains("point"));
}

#[test]
fn point_inside_honors_trigger_mode_and_ignore_entity() {
    let mut world = World::new();
    let config = PhysicsSettings3D {
        queries_hit_triggers: false,
        ..PhysicsSettings3D::default()
    };
    world.insert_resource(config.clone());
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));

    enter_world(&mut world, |scope| {
        let trigger_entity = acacia_entity_create();
        let solid_entity = acacia_entity_create();

        scope.with_mut(|world| {
            let static_rb = Rigidbody3D::default().with_body_type(acacia_core::BodyType::Static);
            let trigger_props = ColliderProps3D {
                is_trigger: true,
                ..ColliderProps3D::default()
            };
            let solid_props = ColliderProps3D::default();

            let pw = world.resource_mut::<PhysicsWorld3D>();
            pw.sync_entity(
                acacia_core::Entity::from(trigger_entity),
                &static_rb,
                &WorldTransform3D::identity(),
                Some(&Collider3D::sphere(1.0)),
                Some(&trigger_props),
                &config,
            );
            pw.sync_entity(
                acacia_core::Entity::from(solid_entity),
                &static_rb,
                &WorldTransform3D::identity(),
                Some(&Collider3D::sphere(1.0)),
                Some(&solid_props),
                &config,
            );
            pw.step(&config);
        });

        let mut buf = [FfiEntity(0); 8];

        let mut only_triggers = query();
        only_triggers.trigger_mode = 3;
        // SAFETY: `buf` holds `buf.len()` writable entities.
        let count =
            unsafe { acacia_physics3d_point_inside(origin(), only_triggers, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(count, 1);
        assert_eq!(buf[0].0, trigger_entity.0);

        let mut ignore_solid = query();
        ignore_solid.trigger_mode = 2;
        ignore_solid.has_ignore = 1;
        ignore_solid.ignore_entity = solid_entity.0;
        // SAFETY: `buf` holds `buf.len()` writable entities.
        let count =
            unsafe { acacia_physics3d_point_inside(origin(), ignore_solid, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(count, 1);
        assert_eq!(buf[0].0, trigger_entity.0);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_raycast_hit_layout() {
    assert_eq!(std::mem::size_of::<FfiRaycastHit>(), 40);
    assert_eq!(std::mem::align_of::<FfiRaycastHit>(), 8);
}

#[test]
fn ffi_physics_query_layout() {
    assert_eq!(std::mem::size_of::<FfiPhysicsQuery>(), 16);
    assert_eq!(std::mem::align_of::<FfiPhysicsQuery>(), 8);
}

#[test]
fn spherecast_without_physics_world_returns_false() {
    let mut hit = blank_hit();
    let result = acacia_physics3d_spherecast(origin(), 1.0, direction(), 100.0, query(), Out::from(&mut hit));
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn spherecast_null_out_returns_false() {
    let result = acacia_physics3d_spherecast(origin(), 1.0, direction(), 100.0, query(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn boxcast_without_physics_world_returns_false() {
    let half = FfiVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let mut hit = blank_hit();
    let result = acacia_physics3d_boxcast(
        origin(),
        half,
        rotation(),
        direction(),
        100.0,
        query(),
        Out::from(&mut hit),
    );
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn boxcast_null_out_returns_false() {
    let half = FfiVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let result = acacia_physics3d_boxcast(origin(), half, rotation(), direction(), 100.0, query(), Out::null());
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn depenetration_validates_inputs_and_world() {
    let sphere = FfiQueryShape3D {
        kind: 0,
        pad0: 0,
        pad1: 0,
        pad2: 0,
        a: 0.5,
        b: 0.0,
        c: 0.0,
    };
    assert_eq!(
        acacia_physics3d_depenetration(sphere, origin(), rotation(), 0.0, query(), Out::null()),
        StatusCode::InvalidArgument
    );

    let mut out = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    let bad_kind = FfiQueryShape3D { kind: 9, ..sphere };
    assert_eq!(
        acacia_physics3d_depenetration(bad_kind, origin(), rotation(), 0.0, query(), Out::from(&mut out)),
        StatusCode::InvalidArgument
    );

    assert_eq!(
        acacia_physics3d_depenetration(sphere, origin(), rotation(), -0.1, query(), Out::from(&mut out)),
        StatusCode::InvalidArgument
    );

    assert_eq!(
        acacia_physics3d_depenetration(sphere, origin(), rotation(), 0.0, query(), Out::from(&mut out)),
        StatusCode::InternalError
    );
}

#[test]
fn depenetration_pushes_overlapping_shapes_out_of_collider() {
    let mut world = World::new();
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new())));
    world.insert_resource(PhysicsSettings3D::default());

    enter_world(&mut world, |scope| {
        let wall_entity = acacia_entity_create();
        scope.with_mut(|world| {
            let config = world.resource::<PhysicsSettings3D>().clone();
            let static_rb = Rigidbody3D::default().with_body_type(acacia_core::BodyType::Static);
            let pw = world.resource_mut::<PhysicsWorld3D>();
            pw.sync_entity(
                acacia_core::Entity::from(wall_entity),
                &static_rb,
                &WorldTransform3D::identity(),
                Some(&Collider3D::sphere(1.0)),
                Some(&ColliderProps3D::default()),
                &config,
            );
            pw.step(&config);
        });

        let overlap_origin = FfiVec3 { x: 0.5, y: 0.0, z: 0.0 };
        let sphere = FfiQueryShape3D {
            kind: 0,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.0,
            c: 0.0,
        };
        let mut push = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert_eq!(
            acacia_physics3d_depenetration(sphere, overlap_origin, rotation(), 0.01, query(), Out::from(&mut push)),
            StatusCode::Ok
        );
        assert!(push.x > 0.5, "expected positive X depenetration push, got {push:?}");

        let bx = FfiQueryShape3D {
            kind: 1,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.5,
            c: 0.5,
        };
        assert_eq!(
            acacia_physics3d_depenetration(bx, overlap_origin, rotation(), 0.01, query(), Out::from(&mut push)),
            StatusCode::Ok
        );
        assert!(push.x > 0.5, "expected box depenetration push, got {push:?}");

        let capsule = FfiQueryShape3D {
            kind: 2,
            pad0: 0,
            pad1: 0,
            pad2: 0,
            a: 0.5,
            b: 0.5,
            c: 0.0,
        };
        assert_eq!(
            acacia_physics3d_depenetration(capsule, overlap_origin, rotation(), 0.01, query(), Out::from(&mut push)),
            StatusCode::Ok
        );
        assert!(push.x > 0.5, "expected capsule depenetration push, got {push:?}");

        let mut ignore_wall = query();
        ignore_wall.has_ignore = 1;
        ignore_wall.ignore_entity = wall_entity.0;
        assert_eq!(
            acacia_physics3d_depenetration(
                sphere,
                overlap_origin,
                rotation(),
                0.01,
                ignore_wall,
                Out::from(&mut push)
            ),
            StatusCode::Ok
        );
        assert_eq!(Vec3::from(push), Vec3::ZERO);

        for shape in [sphere, bx, capsule] {
            let mut hit = blank_hit();
            let did_hit = acacia_physics3d_shapecast(
                shape,
                FfiVec3 { x: 5.0, y: 0.0, z: 0.0 },
                rotation(),
                FfiVec3 {
                    x: -1.0,
                    y: 0.0,
                    z: 0.0,
                },
                10.0,
                query(),
                Out::from(&mut hit),
            );
            assert_eq!(did_hit, FfiBool::TRUE);
            assert_eq!(hit.entity, wall_entity.0);
        }
    })
    .expect("no world is bound");
}
