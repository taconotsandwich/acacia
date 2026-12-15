use acacia_ecs::world::World;

use acacia_physics3d::{Collider3D, ColliderProps3D};
use acacia_physics3d_ffi::collider::{
    COLLIDER_TYPE_BOX, COLLIDER_TYPE_HEIGHTFIELD, COLLIDER_TYPE_SPHERE, COLLIDER_TYPE_TRIMESH,
    acacia_box_collider3d_get, acacia_box_collider3d_set, acacia_capsule_collider3d_get, acacia_capsule_collider3d_set,
    acacia_collider_props3d_get, acacia_collider_props3d_set, acacia_collider3d_get_type, acacia_cone_collider_get,
    acacia_cone_collider_set, acacia_cylinder_collider_get, acacia_cylinder_collider_set,
    acacia_heightfield_collider_set, acacia_sphere_collider_set, acacia_trimesh_collider_set,
};
use acacia_physics3d_ffi::ffi_types::{
    FfiBoxCollider, FfiCapsuleCollider, FfiColliderProps, FfiConeCollider, FfiCylinderCollider, FfiSphereCollider,
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::Vec3;

use crate::written;

/// A box no case sets: every half extent is zero.
const EMPTY_BOX: FfiBoxCollider = FfiBoxCollider {
    half_extents: Vec3::ZERO,
};

/// The props a collider starts with; every case sets a nonzero offset.
fn default_props() -> FfiColliderProps {
    ColliderProps3D::default().into()
}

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
            offset: Vec3::new(1.0, 2.0, 3.0),
            friction: 0.3,
            restitution: 0.8,
            density: 5.0,
            contact_skin: 0.01,
            is_trigger: 1,
            friction_combine: 2,
            restitution_combine: 3,
        };

        let status = acacia_collider_props3d_set(entity, Some(&props));
        assert_eq!(status, StatusCode::Ok);

        let out =
            written(default_props(), |out| acacia_collider_props3d_get(entity, out)).expect("the props were just set");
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
        offset: Vec3::ZERO,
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
        acacia_collider_props3d_set(entity, Some(&props)),
        StatusCode::InvalidArgument
    );

    props.friction_combine = 0;
    props.restitution_combine = 255;
    assert_eq!(
        acacia_collider_props3d_set(entity, Some(&props)),
        StatusCode::InvalidArgument
    );

    props.restitution_combine = 0;
    props.density = 0.0;
    assert_eq!(
        acacia_collider_props3d_set(entity, Some(&props)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn box_collider_round_trip() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let data = FfiBoxCollider {
            half_extents: Vec3::new(1.0, 2.0, 3.0),
        };

        let status = acacia_box_collider3d_set(entity, Some(&data));
        assert_eq!(status, StatusCode::Ok);

        let out = written(EMPTY_BOX, |out| acacia_box_collider3d_get(entity, out)).expect("the box was just set");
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
            half_extents: Vec3::new(2.0, 3.0, 4.0),
        };
        let status = acacia_box_collider3d_set(entity, Some(&data));
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            written(u8::MAX, |out| acacia_collider3d_get_type(entity, out)),
            Ok(COLLIDER_TYPE_BOX)
        );

        let out =
            written(EMPTY_BOX, |out| acacia_box_collider3d_get(entity, out)).expect("the deferred box reads through");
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

        scope.with_mut(|world| match world.get_component::<Collider3D>(e).as_deref() {
            Some(Collider3D::Box { half_extents }) => assert_eq!(half_extents.x, 2.0),
            other => panic!("expected flushed box collider, got {other:?}"),
        });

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
        let status = acacia_sphere_collider_set(entity, Some(&data));
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            written(u8::MAX, |out| acacia_collider3d_get_type(entity, out)),
            Ok(COLLIDER_TYPE_SPHERE)
        );
    })
    .expect("no world is bound");
}

#[test]
fn wrong_variant_returns_component_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let sphere = FfiSphereCollider { radius: 1.0 };
        let status = acacia_sphere_collider_set(entity, Some(&sphere));
        assert_eq!(status, StatusCode::Ok);

        let status = written(EMPTY_BOX, |out| acacia_box_collider3d_get(entity, out));
        assert_eq!(status, Err(StatusCode::ComponentNotFound));
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_get_no_component_returns_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = written(default_props(), |out| acacia_collider_props3d_get(entity, out));
        assert_eq!(status, Err(StatusCode::ComponentNotFound));
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_get_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_collider_props3d_get(entity, Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn collider_props_set_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_collider_props3d_set(entity, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn collider_get_type_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = written(u8::MAX, |out| acacia_collider3d_get_type(entity, out));
        assert_eq!(status, Err(StatusCode::EntityDead));
    })
    .expect("no world is bound");
}

#[test]
fn collider_get_type_no_world_returns_internal_error() {
    let status = written(u8::MAX, |out| acacia_collider3d_get_type(FfiEntity(1), out));
    assert_eq!(status, Err(StatusCode::InternalError));
}

#[test]
fn trimesh_collider_set_stores_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let vertices: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices: [u32; 3] = [0, 1, 2];

        // SAFETY: `vertices` holds 3 vertices of three floats and `indices` one
        // triangle of three indices.
        let status = unsafe { acacia_trimesh_collider_set(entity, vertices.as_ptr(), 3, indices.as_ptr(), 1) };
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            written(u8::MAX, |out| acacia_collider3d_get_type(entity, out)),
            Ok(COLLIDER_TYPE_TRIMESH)
        );
    })
    .expect("no world is bound");
}

#[test]
fn trimesh_collider_set_empty_mesh_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        // SAFETY: both counts are zero, so neither pointer is read.
        let status = unsafe { acacia_trimesh_collider_set(entity, std::ptr::null(), 0, std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "trimesh needs at least one vertex and one triangle");
    })
    .expect("no world is bound");
}

#[test]
fn heightfield_collider_set_stores_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let heights: [f32; 4] = [0.0, 1.0, 2.0, 3.0];

        // SAFETY: `heights` holds the 2 x 2 grid.
        let status = unsafe { acacia_heightfield_collider_set(entity, heights.as_ptr(), 2, 2, 10.0, 1.0, 10.0) };
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            written(u8::MAX, |out| acacia_collider3d_get_type(entity, out)),
            Ok(COLLIDER_TYPE_HEIGHTFIELD)
        );
    })
    .expect("no world is bound");
}

#[test]
fn heightfield_collider_set_empty_grid_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let heights = [0.0_f32; 4];
        for (ptr, rows, cols) in [
            (std::ptr::null(), 0, 0),
            (heights.as_ptr(), 2, 0),
            (heights.as_ptr(), 0, 2),
        ] {
            // SAFETY: one dimension is zero, so the export refuses the grid
            // before reading `ptr`.
            let status = unsafe { acacia_heightfield_collider_set(entity, ptr, rows, cols, 1.0, 1.0, 1.0) };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), "heightfield needs at least one row and one column");
        }
    })
    .expect("no world is bound");
}

#[test]
fn trimesh_collider_set_null_vertices_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let indices: [u32; 3] = [0, 1, 2];
        // SAFETY: `vertices_ptr` is null, which the export refuses before
        // reading; `indices` holds one triangle.
        let status = unsafe { acacia_trimesh_collider_set(entity, std::ptr::null(), 3, indices.as_ptr(), 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "vertices_ptr: null pointer with length 3");
    })
    .expect("no world is bound");
}

#[test]
fn heightfield_collider_set_overflowing_size_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let heights = [0.0_f32; 4];
        // SAFETY: `i32::MAX * i32::MAX` heights cannot fit in memory, so the
        // export refuses the size before reading `heights`.
        let status =
            unsafe { acacia_heightfield_collider_set(entity, heights.as_ptr(), i32::MAX, i32::MAX, 1.0, 1.0, 1.0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "heights_ptr: length too large: 4611686014132420609");
    })
    .expect("no world is bound");
}

#[test]
fn capsule_cone_and_cylinder_colliders_roundtrip_and_reject_dead_entities() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let alive = acacia_entity_create();
        let dead = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(dead);

        let cap = FfiCapsuleCollider {
            half_height: 1.5,
            radius: 0.4,
        };
        assert_eq!(acacia_capsule_collider3d_set(alive, Some(&cap)), StatusCode::Ok);
        let got_cap = written(
            FfiCapsuleCollider {
                half_height: 0.0,
                radius: 0.0,
            },
            |out| acacia_capsule_collider3d_get(alive, out),
        )
        .expect("alive capsule get");
        assert_eq!(got_cap, cap);
        assert_eq!(
            written(cap, |out| acacia_capsule_collider3d_get(dead, out)),
            Err(StatusCode::EntityDead)
        );

        let cone = FfiConeCollider {
            half_height: 2.0,
            radius: 0.75,
        };
        assert_eq!(acacia_cone_collider_set(alive, Some(&cone)), StatusCode::Ok);
        let got_cone = written(
            FfiConeCollider {
                half_height: 0.0,
                radius: 0.0,
            },
            |out| acacia_cone_collider_get(alive, out),
        )
        .expect("alive cone get");
        assert_eq!(got_cone, cone);
        assert_eq!(
            written(cone, |out| acacia_cone_collider_get(dead, out)),
            Err(StatusCode::EntityDead)
        );

        let cyl = FfiCylinderCollider {
            half_height: 1.25,
            radius: 0.6,
        };
        assert_eq!(acacia_cylinder_collider_set(alive, Some(&cyl)), StatusCode::Ok);
        let got_cyl = written(
            FfiCylinderCollider {
                half_height: 0.0,
                radius: 0.0,
            },
            |out| acacia_cylinder_collider_get(alive, out),
        )
        .expect("alive cylinder get");
        assert_eq!(got_cyl, cyl);
        assert_eq!(acacia_cylinder_collider_set(dead, Some(&cyl)), StatusCode::EntityDead);
    })
    .expect("no world is bound");
}
