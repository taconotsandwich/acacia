// Buffer arguments go through the shared ABI readers: a bad buffer keeps the
// export's status and records `"<arg>: <reason>"` as the last error.

fn with_empty_terrain(test: impl FnOnce(FfiEntity)) {
    let mut world = World::new();
    register_components(&mut world);
    let terrain_entity = spawn_empty_terrain(&mut world, HeightmapFormat::R32Float, 4);
    with_scoped_world(&mut world, || test(FfiEntity::from(terrain_entity)));
}

#[test]
fn write_heights_rejects_null_and_misaligned_heights() {
    with_empty_terrain(|entity| {
        create_scripted_tile(entity, 4);
        // SAFETY: the null buffer is rejected before any read.
        let status =
            unsafe { acacia_terrain3d_write_heights(entity, 0, 0, 0, 0, 2, 2, std::ptr::null(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "heights_ptr: null pointer with length 4");

        let floats = [1.0f32; 2];
        let misaligned = floats.as_ptr().cast::<u8>().wrapping_add(1).cast::<f32>();
        // SAFETY: the misaligned pointer is rejected before any read.
        let status =
            unsafe { acacia_terrain3d_write_heights(entity, 0, 0, 0, 0, 1, 1, misaligned, 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "heights_ptr: misaligned pointer for alignment 4"
        );
    });
}

#[test]
fn write_heights_reads_null_empty_heights_as_an_empty_buffer() {
    with_empty_terrain(|entity| {
        create_scripted_tile(entity, 4);
        // SAFETY: a zero length reads nothing, so null is an empty buffer.
        let status =
            unsafe { acacia_terrain3d_write_heights(entity, 0, 0, 0, 0, 2, 2, std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "terrain write_heights expects region_w * region_h heights"
        );
    });
}

#[test]
fn read_heights_rejects_null_output_with_a_length() {
    with_empty_terrain(|entity| {
        create_scripted_tile(entity, 4);
        // SAFETY: the null buffer is rejected before any write.
        let status = unsafe {
            acacia_terrain3d_read_heights(entity, 0, 0, 0, 0, 2, 2, std::ptr::null_mut(), 4)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "out_heights_ptr: null pointer with length 4"
        );
    });
}

#[test]
fn create_tile_rejects_null_channels_with_a_length() {
    with_empty_terrain(|entity| {
        let heights = ramp_heights(4, 1.0);
        let create = |heights: *const f32, splats_len: u32, holes_len: u32| {
            // SAFETY: `heights` is null or holds the 16 floats the call names;
            // each null channel is rejected before any read.
            unsafe {
                acacia_terrain3d_create_tile(
                    entity,
                    0,
                    0,
                    heights,
                    16,
                    std::ptr::null(),
                    splats_len,
                    std::ptr::null(),
                    holes_len,
                )
            }
        };

        assert_eq!(create(std::ptr::null(), 0, 0), StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "heights_ptr: null pointer with length 16"
        );
        assert_eq!(create(heights.as_ptr(), 64, 0), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "splats_ptr: null pointer with length 64");
        assert_eq!(create(heights.as_ptr(), 0, 16), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "holes_ptr: null pointer with length 16");
        // Every rejection left the cell empty.
        assert_eq!(create(heights.as_ptr(), 0, 0), StatusCode::Ok);
    });
}

#[test]
fn sample_splat_rejects_negative_and_null_weight_buffers() {
    with_empty_terrain(|entity| {
        let sample = |max_weights: i32| {
            // SAFETY: the null buffer is rejected before any write.
            unsafe {
                acacia_terrain3d_sample_splat(entity, 0.0, 0.0, std::ptr::null_mut(), max_weights)
            }
        };
        assert_eq!(sample(-1), -1);
        assert_eq!(peek_last_error(), "out_weights: negative length -1");
        assert_eq!(sample(4), -1);
        assert_eq!(peek_last_error(), "out_weights: null pointer with length 4");
    });
}
