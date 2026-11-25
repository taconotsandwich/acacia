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
                ShadowCaster2D {
                    shape: vec![Vec2::ONE],
                },
            );
        });

        // SAFETY: the buffer is null, and the export rejects it before reading.
        let status = unsafe { acacia_shadow_caster2d_set(entity, std::ptr::null(), 3) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "verts: null pointer with length 3");

        // SAFETY: a null buffer is a size query; nothing is written.
        let count = unsafe { acacia_shadow_caster2d_get(entity, std::ptr::null_mut(), 0) };
        assert_eq!(count, 1);
    })
    .expect("no world is bound");
}

#[test]
fn light2d_get_null_out_names_the_slot() {
    crate::register();
    let status = acacia_light2d_get(FfiEntity(1), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out: null pointer");
}
