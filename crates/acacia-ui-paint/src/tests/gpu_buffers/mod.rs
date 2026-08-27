use super::*;

#[test]
fn view_matrix_key_tracks_bitwise_matrix_changes() {
    let first = orthographic_2d(800.0, 600.0);
    let same = orthographic_2d(800.0, 600.0);
    let resized = orthographic_2d(1024.0, 600.0);

    assert_eq!(view_matrix_key(&first), view_matrix_key(&same));
    assert_ne!(view_matrix_key(&first), view_matrix_key(&resized));
}

#[test]
fn cache_bytes_changed_skips_identical_payloads() {
    let mut cache = Vec::new();
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(!cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 4]));
    assert_eq!(cache, vec![1, 2, 4]);
}

/// A `mat3x3<f32>` in a uniform is not nine contiguous floats: WGSL aligns
/// each column to 16 bytes, so the third column starts at float 8 rather than
/// float 6. Getting this wrong reads a matrix nobody wrote and shows a picture
/// nothing produced, which no compiler and no type catches.
#[test]
fn a_three_by_three_matrix_is_padded_a_column_at_a_time() {
    let matrix = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    assert_eq!(
        padded_columns(matrix),
        [1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0, 7.0, 8.0, 9.0, 0.0]
    );
}

/// The uniform's fields are written at four separate offsets, so the offsets
/// and the size are one description of one struct and have to stay one.
///
/// Each field starts where the one before it ends and on its own alignment: a
/// field that overlaps its neighbour is written and then overwritten, which
/// looks like a decoder bug from every direction except this one. The three
/// 16-aligned fields come first so the 8-aligned `mat3x2` cannot open a hole,
/// and the struct rounds up to 16 -- so the tail is padding rather than a
/// field nobody wrote to.
#[test]
fn the_colour_uniform_offsets_tile_the_buffer_exactly() {
    let fields: [(u64, u64, u64); 4] = [
        (0, 64, 16),                            // yuv_conversion_matrix
        (VIDEO_GAMUT_MATRIX_OFFSET, 48, 16),    // gamut_conversion_matrix
        (VIDEO_TRANSFER_OFFSET, 16, 16),        // src_transfer_function
        (VIDEO_SAMPLE_TRANSFORM_OFFSET, 24, 8), // sample_transform
    ];
    let mut end = 0;
    for (offset, size, align) in fields {
        assert_eq!(offset % align, 0, "offset {offset} is not {align}-aligned");
        assert_eq!(
            offset, end,
            "field at {offset} does not follow the one before"
        );
        end = offset + size;
    }
    assert!(end <= VIDEO_COLOR_UNIFORM_SIZE, "fields overrun the buffer");
    assert_eq!(VIDEO_COLOR_UNIFORM_SIZE, end.next_multiple_of(16));
}
