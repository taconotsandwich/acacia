use super::*;

#[test]
fn transparent_targets_receive_premultiplied_source_over_pixels() {
    let mut frame = [0; 4];

    blend_pixel(&mut frame, 1, 0, 0, [200, 100, 50, 128]);

    assert_eq!(frame, [100, 50, 25, 128]);
}

#[test]
fn clear_rect_only_removes_the_requested_pixels() {
    let mut frame = [255; 4 * 4 * 4];

    clear_rgba_rect(&mut frame, 4, 4, [1, 1, 2, 2]);

    for y in 0..4 {
        for x in 0..4 {
            let pixel = &frame[((y * 4 + x) * 4)..((y * 4 + x + 1) * 4)];
            let cleared = (1..3).contains(&x) && (1..3).contains(&y);
            assert_eq!(pixel, if cleared { &[0; 4] } else { &[255; 4] });
        }
    }
}
