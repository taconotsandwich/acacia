use acacia_ecs::world::World;

use acacia_physics3d::ffi::collider::{
    COLLIDER_TYPE_BOX, COLLIDER_TYPE_HEIGHTFIELD, COLLIDER_TYPE_SPHERE, COLLIDER_TYPE_TRIMESH,
    FfiBoxCollider, FfiColliderProps, FfiSphereCollider, acacia_box_collider_get,
    acacia_box_collider_set, acacia_collider_get_type, acacia_collider_props_get,
    acacia_collider_props_set, acacia_heightfield_collider_set, acacia_sphere_collider_set,
    acacia_trimesh_collider_set,
};
use acacia_physics3d::{Collider3D, ColliderProps3D};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<ColliderProps3D>("ColliderProps3D");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

#[test]
fn collider_props_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let props = FfiColliderProps {
            collision_membership: 1,
            collision_mask: u32::MAX,
            offset: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            friction: 0.3,
            restitution: 0.8,
            density: 5.0,
            contact_skin: 0.01,
            is_trigger: 1,
            friction_combine: 2,
            restitution_combine: 3,
        };

        let status =
            unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiColliderProps {
            collision_membership: 1,
            collision_mask: u32::MAX,
            offset: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            friction: 0.0,
            restitution: 0.0,
            density: 0.0,
            contact_skin: 0.0,
            is_trigger: 0,
            friction_combine: 0,
            restitution_combine: 0,
        };
        let status =
            unsafe { acacia_collider_props_get(entity, &mut out as *mut FfiColliderProps) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.offset.x, 1.0);
        assert_eq!(out.offset.y, 2.0);
        assert_eq!(out.offset.z, 3.0);
        assert_eq!(out.is_trigger, 1);
        assert_eq!(out.friction, 0.3);
        assert_eq!(out.restitution, 0.8);
        assert_eq!(out.friction_combine, 2);
        assert_eq!(out.restitution_combine, 3);
        assert_eq!(out.density, 5.0);
        assert_eq!(out.contact_skin, 0.01);
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_reject_invalid_ffi_values() {
    let entity = FfiEntity(1);
    let mut props = FfiColliderProps {
        collision_membership: 1,
        collision_mask: u32::MAX,
        offset: FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        friction: 0.3,
        restitution: 0.8,
        density: 5.0,
        contact_skin: 0.01,
        is_trigger: 0,
        friction_combine: 0,
        restitution_combine: 0,
    };

    props.friction_combine = 255;
    assert_eq!(
        unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) },
        StatusCode::InvalidArgument
    );

    props.friction_combine = 0;
    props.restitution_combine = 255;
    assert_eq!(
        unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) },
        StatusCode::InvalidArgument
    );

    props.restitution_combine = 0;
    props.density = 0.0;
    assert_eq!(
        unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) },
        StatusCode::InvalidArgument
    );
}

#[test]
fn box_collider_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let data = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        };

        let status = unsafe { acacia_box_collider_set(entity, &data as *const FfiBoxCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let status = unsafe { acacia_box_collider_get(entity, &mut out as *mut FfiBoxCollider) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.half_extents.x, 1.0);
        assert_eq!(out.half_extents.y, 2.0);
        assert_eq!(out.half_extents.z, 3.0);
    })
    .expect("no world is bound");
}

#[test]
fn deferred_box_collider_reads_through_and_flushes() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, Collider3D::Sphere { radius: 1.0 }));

        enter_deferred();
        begin_script_overlay();

        let data = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 2.0,
                y: 3.0,
                z: 4.0,
            },
        };
        let status = unsafe { acacia_box_collider_set(entity, &data as *const FfiBoxCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut kind = 0;
        assert_eq!(
            unsafe { acacia_collider_get_type(entity, &mut kind as *mut u8) },
            StatusCode::Ok
        );
        assert_eq!(kind, COLLIDER_TYPE_BOX);

        let mut out = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        assert_eq!(
            unsafe { acacia_box_collider_get(entity, &mut out as *mut FfiBoxCollider) },
            StatusCode::Ok
        );
        assert_eq!(out.half_extents.x, 2.0);

        scope.with_mut(|world| {
            assert!(
                matches!(
                    world.get_component::<Collider3D>(e),
                    Some(collider) if matches!(&*collider, Collider3D::Sphere { .. })
                ),
                "deferred collider write must not touch the live world before flush"
            );
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(
            |world| match world.get_component::<Collider3D>(e).as_deref() {
                Some(Collider3D::Box { half_extents }) => assert_eq!(half_extents.x, 2.0),
                other => panic!("expected flushed box collider, got {other:?}"),
            },
        );

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn collider_get_type_returns_correct_discriminant() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let data = FfiSphereCollider { radius: 1.0 };
        let status =
            unsafe { acacia_sphere_collider_set(entity, &data as *const FfiSphereCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_SPHERE);
    })
    .expect("no world is bound");
}

#[test]
fn wrong_variant_returns_component_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let sphere = FfiSphereCollider { radius: 1.0 };
        let status =
            unsafe { acacia_sphere_collider_set(entity, &sphere as *const FfiSphereCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let status = unsafe { acacia_box_collider_get(entity, &mut out as *mut FfiBoxCollider) };
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_get_no_component_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut out = FfiColliderProps {
            collision_membership: 1,
            collision_mask: u32::MAX,
            offset: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            friction: 0.0,
            restitution: 0.0,
            density: 0.0,
            contact_skin: 0.0,
            is_trigger: 0,
            friction_combine: 0,
            restitution_combine: 0,
        };
        let status =
            unsafe { acacia_collider_props_get(entity, &mut out as *mut FfiColliderProps) };
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_get_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_collider_props_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_set_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe { acacia_collider_props_set(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn collider_get_type_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut disc: u8 = 0;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn collider_get_type_no_world_returns_internal_error() {
    let mut disc: u8 = 0;
    let status = unsafe { acacia_collider_get_type(FfiEntity(1), &mut disc as *mut u8) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn trimesh_collider_set_stores_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let vertices: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices: [u32; 3] = [0, 1, 2];

        let status = unsafe {
            acacia_trimesh_collider_set(entity, vertices.as_ptr(), 3, indices.as_ptr(), 1)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_TRIMESH);
    })
    .expect("no world is bound");
}

#[test]
fn trimesh_collider_set_null_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_trimesh_collider_set(entity, std::ptr::null(), 0, std::ptr::null(), 0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn heightfield_collider_set_stores_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let heights: [f32; 4] = [0.0, 1.0, 2.0, 3.0];

        let status = unsafe {
            acacia_heightfield_collider_set(entity, heights.as_ptr(), 2, 2, 10.0, 1.0, 10.0)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_HEIGHTFIELD);
    })
    .expect("no world is bound");
}

#[test]
fn heightfield_collider_set_null_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_heightfield_collider_set(entity, std::ptr::null(), 0, 0, 1.0, 1.0, 1.0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}
