use super::*;

#[cfg(test)]
mod tests {
    use acacia_ecs::{transform3d::LocalTransform3D, world::World};

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::transform3d::acacia_entity_set_transform_3d;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::types::{FfiComponentTypeId, FfiQuat, FfiTransform3D, FfiVec3};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world
    }

    fn local_transform_type_id() -> FfiComponentTypeId {
        FfiComponentTypeId(acacia_core::ComponentTypeId::of::<LocalTransform3D>().0)
    }

    fn identity_transform() -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }
    }

    #[test]
    fn has_component_false_without_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn has_component_true_after_adding() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };

        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::TRUE);

        clear_world_ptr();
    }

    #[test]
    fn has_component_false_for_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };
        crate::ffi::entity::acacia_entity_destroy(entity);

        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn has_component_no_world_returns_false() {
        clear_world_ptr();
        let result = acacia_entity_has_component(FfiEntity(1), local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn add_component_success() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        let lt: LocalTransform3D = t.into();
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_entity_has_component(entity, local_transform_type_id()),
            FfiBool::TRUE
        );

        clear_world_ptr();
    }

    #[test]
    fn add_component_overwrite() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        let lt: LocalTransform3D = t.into();
        unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn add_component_null_data_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                std::ptr::null(),
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_component_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let lt = LocalTransform3D::default();
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn add_component_unregistered_type_returns_component_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let unknown_type_id = FfiComponentTypeId(0xDEAD_BEEF);
        let buf = [0u8; 4];
        let status = unsafe {
            acacia_entity_add_component(entity, unknown_type_id, buf.as_ptr(), buf.len())
        };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn add_component_wrong_size_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let buf = [0u8; 1];
        let status = unsafe {
            acacia_entity_add_component(entity, local_transform_type_id(), buf.as_ptr(), buf.len())
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn add_component_no_world_returns_internal_error() {
        clear_world_ptr();
        let buf = [0u8; std::mem::size_of::<LocalTransform3D>()];
        let status = unsafe {
            acacia_entity_add_component(
                FfiEntity(1),
                local_transform_type_id(),
                buf.as_ptr(),
                buf.len(),
            )
        };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn remove_component_success() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let t = identity_transform();
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_entity_has_component(entity, local_transform_type_id()),
            FfiBool::FALSE
        );

        clear_world_ptr();
    }

    #[test]
    fn remove_component_not_present_returns_ok() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn remove_component_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn remove_component_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_remove_component(FfiEntity(1), local_transform_type_id());
        assert_eq!(status, StatusCode::InternalError);
    }
}
