use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn a_texture_of_zero_clears_an_element_and_an_unknown_one_is_refused() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas = FfiEntity::from(scope.with_mut(|world| world.spawn()));
        assert_eq!(
            acacia_ui_canvas_add(canvas, Some(&default_ffi_canvas())),
            StatusCode::Ok
        );

        let element = FfiEntity::from(acacia_core::Entity::new(1, 1));
        assert_eq!(acacia_ui_element_texture_set(canvas, element, 0), StatusCode::Ok);
        assert_eq!(
            acacia_ui_element_texture_set(canvas, element, 7),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "no texture has this handle");

        assert_eq!(acacia_ui_element_render_texture_set(canvas, element, 0), StatusCode::Ok);
        assert_eq!(
            acacia_ui_element_render_texture_set(canvas, element, 7),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "no render texture has this handle");
    })
    .expect("no world is bound");
}
