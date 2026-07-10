#[cfg(test)]
use acacia_physics3d::Collider3D;
#[cfg(test)]
use acacia_physics3d::ColliderProps3D;
#[cfg(test)]
use acacia_scripting_core::{FfiEntity, StatusCode};

mod complex_shapes;
mod helpers;
mod props;
mod simple_shapes;
mod type_query;
mod types;

pub use complex_shapes::{acacia_heightfield_collider_set, acacia_trimesh_collider_set};
pub use props::{acacia_collider_props_get, acacia_collider_props_set};
pub use simple_shapes::{
    acacia_box_collider_get, acacia_box_collider_set, acacia_capsule_collider_get,
    acacia_capsule_collider_set, acacia_cone_collider_get, acacia_cone_collider_set,
    acacia_cylinder_collider_get, acacia_cylinder_collider_set, acacia_sphere_collider_get,
    acacia_sphere_collider_set,
};
pub use type_query::acacia_collider_get_type;
pub use types::{
    FfiBoxCollider, FfiCapsuleCollider, FfiColliderProps, FfiConeCollider, FfiCylinderCollider,
    FfiSphereCollider, COLLIDER_TYPE_BOX, COLLIDER_TYPE_CAPSULE, COLLIDER_TYPE_CONE,
    COLLIDER_TYPE_CONVEX_HULL, COLLIDER_TYPE_CYLINDER, COLLIDER_TYPE_HEIGHTFIELD,
    COLLIDER_TYPE_SPHERE, COLLIDER_TYPE_TRIMESH,
};

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };
    use acacia_scripting_core::FfiVec3;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Collider3D>("Collider3D");
        world.register_component::<ColliderProps3D>("ColliderProps");
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    #[test]
    fn collider_props_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let props = FfiColliderProps {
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

        clear_world_ptr();
    }

    #[test]
    fn collider_props_reject_invalid_ffi_values() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let mut props = FfiColliderProps {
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
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn deferred_box_collider_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, Collider3D::Sphere { radius: 1.0 });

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

        assert!(
            matches!(
                world.get_component::<Collider3D>(e),
                Some(Collider3D::Sphere { .. })
            ),
            "deferred collider write must not touch the live world before flush"
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        match world.get_component::<Collider3D>(e) {
            Some(Collider3D::Box { half_extents }) => assert_eq!(half_extents.x, 2.0),
            other => panic!("expected flushed box collider, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn collider_get_type_returns_correct_discriminant() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let data = FfiSphereCollider { radius: 1.0 };
        let status =
            unsafe { acacia_sphere_collider_set(entity, &data as *const FfiSphereCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_SPHERE);

        clear_world_ptr();
    }

    #[test]
    fn wrong_variant_returns_component_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn collider_props_get_no_component_returns_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiColliderProps {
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

        clear_world_ptr();
    }

    #[test]
    fn collider_props_get_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_collider_props_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_set_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_collider_props_set(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn collider_get_type_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut disc: u8 = 0;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn collider_get_type_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut disc: u8 = 0;
        let status = unsafe { acacia_collider_get_type(FfiEntity(1), &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn trimesh_collider_set_stores_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn trimesh_collider_set_null_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_trimesh_collider_set(entity, std::ptr::null(), 0, std::ptr::null(), 0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn heightfield_collider_set_stores_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn heightfield_collider_set_null_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_heightfield_collider_set(entity, std::ptr::null(), 0, 0, 1.0, 1.0, 1.0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }
}
