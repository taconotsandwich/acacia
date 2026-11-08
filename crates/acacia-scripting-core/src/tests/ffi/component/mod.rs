use acacia_ecs::{transform3d::LocalTransform3D, world::World};
use std::alloc::Layout;

use super::*;
use crate::ffi::entity::acacia_entity_create;
use crate::ffi::transform3d::acacia_entity_set_transform_3d;
use crate::ffi::world_ptr::enter_world;
use crate::types::{FfiComponentTypeId, FfiQuat, FfiTransform3D, FfiVec3};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world
}

fn setup_byte_world() -> (World, FfiComponentTypeId) {
    let mut world = World::new();
    let type_id = acacia_core::ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        type_id,
        Layout::new::<u32>(),
        None,
        None,
        "FfiDynamic",
    );
    (world, FfiComponentTypeId(type_id.0))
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
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn has_component_true_after_adding() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let t = identity_transform();
        // SAFETY: the pointer is a live local value of the length passed with it.
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };

        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn has_component_false_for_dead_entity() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let t = identity_transform();
        // SAFETY: the pointer is a live local value of the length passed with it.
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };
        crate::ffi::entity::acacia_entity_destroy(entity);

        let result = acacia_entity_has_component(entity, local_transform_type_id());
        assert_eq!(result, FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn has_component_no_world_returns_false() {
    let result = acacia_entity_has_component(FfiEntity(1), local_transform_type_id());
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn add_component_success() {
    let (mut world, type_id) = setup_byte_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let bytes = 42u32.to_ne_bytes();
        let status =
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            unsafe { acacia_entity_add_component(entity, type_id, bytes.as_ptr(), bytes.len()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_has_component(entity, type_id), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn add_component_overwrite() {
    let (mut world, type_id) = setup_byte_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let bytes = 42u32.to_ne_bytes();
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe { acacia_entity_add_component(entity, type_id, bytes.as_ptr(), bytes.len()) };
        let status =
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            unsafe { acacia_entity_add_component(entity, type_id, bytes.as_ptr(), bytes.len()) };
        assert_eq!(status, StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn add_component_null_data_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                std::ptr::null(),
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            format!(
                "data: null pointer with length {}",
                std::mem::size_of::<LocalTransform3D>()
            )
        );
    })
    .expect("no world is bound");
}

#[test]
fn add_component_null_empty_data_is_still_rejected_before_liveness() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        // SAFETY: null buffers with a zero length are empty and never read.
        let status = unsafe {
            acacia_entity_add_component(entity, local_transform_type_id(), std::ptr::null(), 0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "data: null pointer with length 0"
        );
    })
    .expect("no world is bound");
}

#[test]
fn get_component_copies_the_component_bytes() {
    let (mut world, type_id) = setup_byte_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let bytes = 42u32.to_ne_bytes();
        let status =
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            unsafe { acacia_entity_add_component(entity, type_id, bytes.as_ptr(), bytes.len()) };
        assert_eq!(status, StatusCode::Ok);
        let mut out = [0u8; 8];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_component(entity, type_id, out.as_mut_ptr(), out.len() as u32)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out[..4], bytes);
        assert_eq!(out[4..], [0; 4]);

        let mut short = [0u8; 2];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_component(entity, type_id, short.as_mut_ptr(), short.len() as u32)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(short, [0; 2]);
    })
    .expect("no world is bound");
}

#[test]
fn get_component_null_buffer_reports_the_argument() {
    let (mut world, type_id) = setup_byte_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status =
            // SAFETY: the null pointer is rejected unread; the others are live local buffers.
            unsafe { acacia_entity_get_component(entity, type_id, std::ptr::null_mut(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "out_buf: null pointer with length 4"
        );
    })
    .expect("no world is bound");
}

#[test]
fn add_and_get_instance_round_trip() {
    let (mut world, type_id) = setup_byte_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let base = 1u32.to_ne_bytes();
        let extra = 2u32.to_ne_bytes();
        let mut index = std::mem::MaybeUninit::uninit();
        for bytes in [base, extra] {
            // SAFETY: each pointer is a live local buffer of the length passed with it.
            let status = unsafe {
                acacia_entity_add_instance(
                    entity,
                    type_id,
                    bytes.as_ptr(),
                    bytes.len(),
                    Some(&mut index),
                )
            };
            assert_eq!(status, StatusCode::Ok);
        }
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { index.assume_init() }, 1);
        assert_eq!(acacia_entity_get_instance_count(entity, type_id), 2);

        let mut out = [0u8; 4];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_instance(entity, type_id, 1, out.as_mut_ptr(), out.len() as u32)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, extra);
    })
    .expect("no world is bound");
}

#[test]
fn add_instance_null_out_index_reports_the_argument() {
    let (mut world, type_id) = setup_byte_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let bytes = 1u32.to_ne_bytes();
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_add_instance(entity, type_id, bytes.as_ptr(), bytes.len(), None)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            crate::error_buffer::peek_last_error(),
            "out_index: null pointer"
        );
        assert_eq!(acacia_entity_get_instance_count(entity, type_id), 0);
    })
    .expect("no world is bound");
}

#[test]
fn add_component_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let lt = LocalTransform3D::default();
        // SAFETY: the pointer is a live local value of the length passed with it.
        let status = unsafe {
            acacia_entity_add_component(
                entity,
                local_transform_type_id(),
                &lt as *const LocalTransform3D as *const u8,
                std::mem::size_of::<LocalTransform3D>(),
            )
        };
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn add_component_unregistered_type_returns_component_not_found() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let unknown_type_id = FfiComponentTypeId(0xDEAD_BEEF);
        let buf = [0u8; 4];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_add_component(entity, unknown_type_id, buf.as_ptr(), buf.len())
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn add_component_wrong_size_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let buf = [0u8; 1];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_add_component(entity, local_transform_type_id(), buf.as_ptr(), buf.len())
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn add_component_no_world_returns_internal_error() {
    let buf = [0u8; std::mem::size_of::<LocalTransform3D>()];
    // SAFETY: each pointer is a live local buffer of the length passed with it.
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
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let t = identity_transform();
        // SAFETY: the pointer is a live local value of the length passed with it.
        unsafe { acacia_entity_set_transform_3d(entity, &t as *const FfiTransform3D) };
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_entity_has_component(entity, local_transform_type_id()),
            FfiBool::FALSE
        );
    })
    .expect("no world is bound");
}

#[test]
fn remove_component_not_present_returns_ok() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn remove_component_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let status = acacia_entity_remove_component(entity, local_transform_type_id());
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn remove_component_no_world_returns_internal_error() {
    let status = acacia_entity_remove_component(FfiEntity(1), local_transform_type_id());
    assert_eq!(status, StatusCode::InternalError);
}
