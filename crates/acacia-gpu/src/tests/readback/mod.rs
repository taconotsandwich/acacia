use super::*;

#[test]
fn padded_rows_round_up_to_the_copy_alignment() {
    assert_eq!(padded_row_bytes(1), COPY_BYTES_PER_ROW_ALIGNMENT);
    assert_eq!(padded_row_bytes(64), 256);
    assert_eq!(padded_row_bytes(65), 512);
}

#[test]
fn unpadding_keeps_each_rows_pixels_top_to_bottom() {
    let padded = 8;
    let rows = [1, 2, 3, 4, 9, 9, 9, 9, 5, 6, 7, 8, 9, 9, 9, 9];
    let mut out = [0; 8];

    unpad_rows(&rows, padded, 4, &mut out, 4, false);

    assert_eq!(out, [1, 2, 3, 4, 5, 6, 7, 8]);
}

#[test]
fn unpadding_bgra_swaps_red_and_blue_of_every_pixel() {
    let rows = [10, 20, 30, 40, 11, 21, 31, 41];
    let mut out = [0; 8];

    unpad_rows(&rows, 8, 8, &mut out, 8, true);

    assert_eq!(out, [30, 20, 10, 40, 31, 21, 11, 41]);
}

#[test]
fn unpadding_into_a_wider_stride_leaves_the_gap_alone() {
    let rows = [1, 2, 3, 4, 5, 6, 7, 8];
    let mut out = [0xEE; 12];

    unpad_rows(&rows, 4, 4, &mut out, 6, false);

    assert_eq!(out, [1, 2, 3, 4, 0xEE, 0xEE, 5, 6, 7, 8, 0xEE, 0xEE]);
}
