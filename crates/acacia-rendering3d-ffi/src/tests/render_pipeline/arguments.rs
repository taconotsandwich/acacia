#[test]
fn feature_text_reads_reject_a_negative_length() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let mut buf = [0u8; 64];
        // SAFETY: a negative length is rejected before anything is written.
        let len = unsafe { acacia_renderer_get_feature_id(0, std::ptr::null(), 0, buf.as_mut_ptr(), -1) };
        assert_eq!(len, 0);
        assert_eq!(peek_last_error(), "out_buf: negative length -1");

        // SAFETY: a negative length is rejected before anything is written.
        let len = unsafe { acacia_renderer_get_feature_name(0, std::ptr::null(), 0, buf.as_mut_ptr(), -1) };
        assert_eq!(len, 0);
        assert_eq!(peek_last_error(), "out_buf: negative length -1");

        // SAFETY: a null buffer is a size query and is never written.
        let len = unsafe { acacia_renderer_get_feature_name(0, std::ptr::null(), 0, std::ptr::null_mut(), 8) };
        assert_eq!(len, -11, "a null buffer asks for the size whatever its length");
    })
    .expect("no world is bound");
}

#[test]
fn set_feature_enabled_reads_the_id_as_utf8() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let id = [0xff_u8, b'a'];
        // SAFETY: `id` is `id.len()` readable bytes.
        let status =
            unsafe { acacia_renderer_set_feature_enabled(0, std::ptr::null(), id.as_ptr(), id.len() as i32, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "id_ptr: invalid UTF-8 at byte 0");

        // SAFETY: a null id with length 0 is the empty id and is never read.
        let status = unsafe { acacia_renderer_set_feature_enabled(0, std::ptr::null(), std::ptr::null(), 0, 0) };
        assert_eq!(status, StatusCode::ReferenceNotFound);
        assert_eq!(
            peek_last_error(),
            "render feature \"\" is not present in the addressed renderer",
            "an empty id reaches the pipeline lookup"
        );
        assert_eq!(feature_enabled(0), 1);
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_reads_the_config_as_a_buffer() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        // SAFETY: a null config with a length is rejected before it is read.
        let status = unsafe { acacia_render_pipeline_apply_config(std::ptr::null(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "config_ptr: null pointer with length 4");

        // SAFETY: a null config with length 0 is the empty config and is never read.
        let status = unsafe { acacia_render_pipeline_apply_config(std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(
            peek_last_error().starts_with("binary value: "),
            "an empty config reaches the decoder: {}",
            peek_last_error()
        );
        assert_eq!(feature_count(), 2);
    })
    .expect("no world is bound");
}
