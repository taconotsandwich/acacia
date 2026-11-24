use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn get_color_null_out_names_the_slot() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (mut r, mut g, mut a) = (-1.0, -1.0, -1.0);
        let status = acacia_material_get_color(
            0,
            0,
            Out::from(&mut r),
            Out::from(&mut g),
            Out::null(),
            Out::from(&mut a),
        );
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_b: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn null_texture_id_names_the_param_and_keeps_the_texture() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (71, 17);
        let texture = uuid::Uuid::new_v4();
        acacia_material_create_unlit(lo, hi, 1.0, 1.0, 1.0, 1.0);
        let status = acacia_material_set_base_texture(lo, hi, Some(texture.as_bytes()));
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            acacia_material_set_base_texture(lo, hi, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");
        let out = read_out(|out| acacia_material_get_base_texture(lo, hi, out));
        assert_eq!(out, *texture.as_bytes());
    })
    .expect("no world is bound");
}

#[test]
fn zero_stylized_texture_id_clears_the_slot() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (72, 17);
        let texture = uuid::Uuid::new_v4();
        acacia_material_create_stylized(lo, hi, 1.0, 1.0, 1.0, 1.0);
        let status = acacia_material_set_stylized_texture(lo, hi, 5, Some(texture.as_bytes()));
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_material_set_stylized_texture(lo, hi, 5, Some(&[0; 16]));
        assert_eq!(status, StatusCode::Ok);
        let out = read_out(|out| acacia_material_get_stylized_texture(lo, hi, 5, out));
        assert_eq!(out, [0; 16]);
    })
    .expect("no world is bound");
}

#[test]
fn null_pbr_slot_words_with_length_name_the_buffer() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (73, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        // SAFETY: a null pointer with a length is rejected before anything is read.
        let status = unsafe { acacia_material_set_pbr_slot(lo, hi, 0, std::ptr::null(), 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "words: null pointer with length 1");
    })
    .expect("no world is bound");
}
