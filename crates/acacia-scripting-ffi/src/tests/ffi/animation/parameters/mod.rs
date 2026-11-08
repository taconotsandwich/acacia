use std::mem::MaybeUninit;

use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::parameter::ParameterLayout;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::ffi::animation::acacia_animator3d_get_speed;

fn world_with_animator() -> (World, FfiEntity) {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    let entity = world.spawn();
    world.add_component(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    (world, FfiEntity::from(entity))
}

#[test]
fn parameter_name_null_with_length_reports_the_argument() {
    // SAFETY: a null name with a non-zero length is rejected before any read.
    let status = unsafe { acacia_animator3d_set_float(FfiEntity(1), std::ptr::null(), 4, 1.0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 4");
}

#[test]
fn parameter_name_negative_length_reports_the_argument() {
    let name = b"speed";
    // SAFETY: a negative length is rejected before the pointer is read.
    let status = unsafe { acacia_animator3d_set_float(FfiEntity(1), name.as_ptr(), -1, 1.0) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "name_ptr: negative length -1");
}

#[test]
fn parameter_name_null_with_zero_length_reads_as_empty() {
    let (mut world, entity) = world_with_animator();
    enter_world(&mut world, |_| {
        // SAFETY: a null name with length 0 is an empty name.
        let status = unsafe { acacia_animator3d_set_float(entity, std::ptr::null(), 0, 1.0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "unknown float parameter");
    })
    .expect("no world is bound");
}

#[test]
fn parameter_getter_null_out_reports_the_argument() {
    let (mut world, entity) = world_with_animator();
    let name = b"speed";
    let len = name.len() as i32;
    enter_world(&mut world, |_| {
        // SAFETY: `name` holds `len` readable bytes.
        let status = unsafe { acacia_animator3d_get_float(entity, name.as_ptr(), len, None) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out: null pointer");

        let mut speed = MaybeUninit::<f32>::uninit();
        assert_eq!(
            acacia_animator3d_get_speed(entity, Some(&mut speed)),
            StatusCode::Ok
        );
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { speed.assume_init() }, 1.0);
        assert_eq!(
            acacia_animator3d_get_speed(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
    })
    .expect("no world is bound");
}
