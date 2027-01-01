use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn shadow_caster2d_set_null_with_length_names_the_buffer() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                ShadowCaster::default().with_shape(vec![Vector2::ONE]).unwrap(),
            );
        });

        // SAFETY: the buffer is null, and the export rejects it before reading.
        let status = unsafe { acacia_shadow_caster_set_shape(entity, std::ptr::null(), 3) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "verts: null pointer with length 3");

        let mut total = 0usize;
        // SAFETY: a null buffer is a size query; nothing is written to it.
        let get_status =
            unsafe { acacia_shadow_caster_get_shape(entity, std::ptr::null_mut(), 0, Out::from(&mut total)) };
        assert_eq!(get_status, StatusCode::Ok);
        assert_eq!(total, 1);
    })
    .expect("no world is bound");
}

#[test]
fn shadow_caster2d_get_null_total_names_the_slot() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        // SAFETY: null buf queries only the count; null total is rejected first.
        let status = unsafe { acacia_shadow_caster_get_shape(FfiEntity(1), std::ptr::null_mut(), 0, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "total: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn ambient_light_get_null_out_names_the_slot() {
    crate::register();
    let status = acacia_ambient_light_get(FfiEntity(1), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");
}
