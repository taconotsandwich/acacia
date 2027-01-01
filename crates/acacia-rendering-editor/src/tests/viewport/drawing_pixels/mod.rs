use super::*;
use acacia_core::Vector2;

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

#[test]
fn triangles_sharing_an_edge_fill_each_pixel_along_it_once() {
    let mut frame = [0; 8 * 8 * 4];
    let color = [200, 100, 50, 128];
    let (a, b, c, d) = ([1.0, 1.0], [7.0, 1.0], [7.0, 7.0], [1.0, 7.0]);

    fill_triangle(&mut frame, 8, 8, [a, b, c], color);
    fill_triangle(&mut frame, 8, 8, [a, d, c], color);

    for y in 0..8 {
        for x in 0..8 {
            let pixel = &frame[((y * 8 + x) * 4)..((y * 8 + x + 1) * 4)];
            let inside = (1..7).contains(&x) && (1..7).contains(&y);
            assert_eq!(
                pixel,
                if inside { &[100, 50, 25, 128] } else { &[0; 4] },
                "pixel ({x}, {y})"
            );
        }
    }
}

/// The alpha of every pixel of an 8 by 8 frame a line from `a` to `b`,
/// `thickness` pixels thick, paints over a transparent frame, row by row.
fn line_alpha(a: (i32, i32), b: (i32, i32), thickness: u32) -> Vec<Vec<u8>> {
    let mut frame = [0; 8 * 8 * 4];
    draw_line(&mut frame, 8, 8, a, b, [200, 100, 50, 128], thickness);
    (0..8)
        .map(|y| (0..8).map(|x| frame[(y * 8 + x) * 4 + 3]).collect())
        .collect()
}

#[test]
fn thick_lines_paint_each_pixel_across_their_minor_axis_once() {
    let horizontal = line_alpha((1, 4), (6, 4), 2);
    for (y, row) in horizontal.iter().enumerate() {
        for (x, alpha) in row.iter().enumerate() {
            let painted = (1..=6).contains(&x) && (4..=5).contains(&y);
            assert_eq!(*alpha, if painted { 128 } else { 0 }, "pixel {x}, {y}");
        }
    }

    let vertical = line_alpha((4, 1), (4, 6), 3);
    for (y, row) in vertical.iter().enumerate() {
        for (x, alpha) in row.iter().enumerate() {
            let painted = (3..=5).contains(&x) && (1..=6).contains(&y);
            assert_eq!(*alpha, if painted { 128 } else { 0 }, "pixel {x}, {y}");
        }
    }

    assert_eq!(line_alpha((1, 4), (6, 4), 0), line_alpha((1, 4), (6, 4), 1));
    assert_eq!(line_alpha((1, 4), (6, 4), 1)[4][1..=6], [128_u8; 6]);
    assert_eq!(line_alpha((1, 4), (6, 4), 1)[5], [0_u8; 8]);
}

#[test]
fn overlay_lines_are_as_thick_as_the_rounded_scale_factor() {
    let painted_rows = |scale_factor: f64| {
        let mut marks = crate::viewport::drawing::OverlayMarks::new(8, 8).with_scale_factor(scale_factor);
        marks.line((1, 4), (6, 4), [200, 100, 50, 128]);
        let mut frame = [0; 8 * 8 * 4];
        marks.paint(&mut frame, None);
        (0..8_usize).filter(|&y| frame[(y * 8 + 3) * 4 + 3] != 0).count()
    };
    assert_eq!(painted_rows(1.0), 1);
    assert_eq!(painted_rows(2.0), 2);
    assert_eq!(painted_rows(2.6), 3);
    assert_eq!(painted_rows(1.4), 1);
    assert_eq!(painted_rows(0.5), 1);
}

#[test]
fn the_2d_grid_spaces_theme_lines_in_logical_pixels() {
    use crate::viewport::drawing::draw_editor_2d_grid;
    use acacia_core::Rect;

    // One world unit per screen pixel: about 48 logical pixels picks a step
    // of 50 at scale 1 and of 100 at scale 2 on the 1, 2, 5 ladder.
    let columns = |scale_factor: f32| {
        let mut frame = vec![0_u8; 200 * 200 * 4];
        draw_editor_2d_grid(
            &mut frame,
            200,
            200,
            Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
            scale_factor,
            None,
        );
        (0..200_usize)
            .map(|x| frame[(10 * 200 + x) * 4 + 3])
            .enumerate()
            .filter(|(_, alpha)| *alpha != 0)
            .collect::<Vec<_>>()
    };
    let minor = (0.06_f32 * 255.0).round() as u8;
    let axis = (0.75_f32 * 255.0).round() as u8;
    assert_eq!(columns(1.0), [(0, minor), (50, minor), (100, axis), (150, minor)]);
    assert_eq!(columns(2.0), [(0, minor), (100, axis)]);
}

#[test]
fn the_2d_grid_draws_one_over_ppu_pixel_lines_when_zoomed_in_and_falls_back_when_zoomed_out() {
    use crate::viewport::drawing::draw_editor_2d_grid;
    use acacia_core::Rect;

    let minor = (0.06_f32 * 255.0).round() as u8;
    let major = (0.12_f32 * 255.0).round() as u8;
    let axis = (0.75_f32 * 255.0).round() as u8;

    // PPU = 4 on rect [-2, 2] over 160px -> 40px/unit -> 10px per art pixel (>= 6px).
    // Vertical lines at world = line / 4: x = 0 (-2.0, major), 10..30 (minor), 40 (-1.0, major),
    // 50..70 (minor), 80 (0.0, axis), 90..110 (minor), 120 (1.0, major), 130..150 (minor).
    let mut zoomed_in = vec![0_u8; 160 * 160 * 4];
    draw_editor_2d_grid(
        &mut zoomed_in,
        160,
        160,
        Rect::from_min_max(Vector2::splat(-2.0), Vector2::splat(2.0)),
        1.0,
        Some(4.0),
    );
    let cols: Vec<(usize, u8)> = (0..160_usize)
        .map(|x| zoomed_in[(5 * 160 + x) * 4 + 3])
        .enumerate()
        .filter(|(_, alpha)| *alpha != 0)
        .collect();
    assert_eq!(
        cols,
        [
            (0, major),
            (10, minor),
            (20, minor),
            (30, minor),
            (40, major),
            (50, minor),
            (60, minor),
            (70, minor),
            (80, axis),
            (90, minor),
            (100, minor),
            (110, minor),
            (120, major),
            (130, minor),
            (140, minor),
            (150, minor),
        ]
    );

    // At scale_factor = 2.0, 10px per art pixel < 6 * 2 = 12px -> falls back to world-unit ladder.
    let mut zoomed_out = vec![0_u8; 160 * 160 * 4];
    draw_editor_2d_grid(
        &mut zoomed_out,
        160,
        160,
        Rect::from_min_max(Vector2::splat(-2.0), Vector2::splat(2.0)),
        2.0,
        Some(4.0),
    );
    let fallback_cols: Vec<(usize, u8)> = (0..160_usize)
        .map(|x| zoomed_out[(5 * 160 + x) * 4 + 3])
        .enumerate()
        .filter(|(_, alpha)| *alpha != 0)
        .collect();
    assert_eq!(fallback_cols, [(80, axis)]);
}

/// The alpha of every pixel of a 16 by 16 frame `paint` draws on, row by row.
fn marks_alpha(paint: impl FnOnce(&mut crate::viewport::drawing::OverlayMarks)) -> Vec<Vec<u8>> {
    let mut marks = crate::viewport::drawing::OverlayMarks::new(16, 16);
    paint(&mut marks);
    let mut frame = [0; 16 * 16 * 4];
    marks.paint(&mut frame, None);
    (0..16)
        .map(|y| (0..16).map(|x| frame[(y * 16 + x) * 4 + 3]).collect())
        .collect()
}

#[test]
fn a_disc_fills_its_diameter_and_blends_each_pixel_once() {
    let alpha = marks_alpha(|marks| marks.disc([8.0, 8.0], 8.0, [200, 100, 50, 128]));
    assert!(alpha.iter().flatten().all(|alpha| *alpha == 0 || *alpha == 128));
    for (x, y) in [(8, 8), (6, 8), (10, 8), (8, 6), (8, 10), (7, 7)] {
        assert_eq!(alpha[y][x], 128, "pixel {x}, {y}");
    }
    for (x, y) in [(2, 8), (14, 8), (8, 2), (8, 14), (3, 3), (12, 12)] {
        assert_eq!(alpha[y][x], 0, "pixel {x}, {y}");
    }
}

#[test]
fn a_ring_leaves_its_middle_open_and_blends_each_pixel_once() {
    let alpha = marks_alpha(|marks| marks.ring([8.0, 8.0], 12.0, 2.0, [200, 100, 50, 128]));
    assert!(alpha.iter().flatten().all(|alpha| *alpha == 0 || *alpha == 128));
    for (x, y) in [(8, 3), (3, 8), (13, 8), (8, 13)] {
        assert_eq!(alpha[y][x], 128, "pixel {x}, {y}");
    }
    for (x, y) in [(8, 8), (8, 6), (6, 8), (9, 9), (1, 1), (8, 1)] {
        assert_eq!(alpha[y][x], 0, "pixel {x}, {y}");
    }
}

#[test]
fn a_thick_line_covers_its_width_along_its_length_and_blends_each_pixel_once() {
    let alpha = marks_alpha(|marks| marks.thick_line([2.0, 8.0], [14.0, 8.0], 3.0, [200, 100, 50, 128]));
    assert!(alpha.iter().flatten().all(|alpha| *alpha == 0 || *alpha == 128));
    for (y, covered) in [(7, 128), (8, 128), (4, 0), (5, 0), (11, 0), (12, 0)] {
        assert_eq!(alpha[y][3..13], [covered; 10], "row {y}");
    }
    assert_eq!(alpha[8][0], 0);
    assert_eq!(alpha[8][15], 0);
}

#[test]
fn degenerate_discs_rings_and_lines_paint_nothing() {
    let blank = vec![vec![0_u8; 16]; 16];
    assert_eq!(marks_alpha(|marks| marks.disc([8.0, 8.0], 0.0, [1, 2, 3, 255])), blank);
    assert_eq!(
        marks_alpha(|marks| marks.ring([8.0, 8.0], 0.0, 2.0, [1, 2, 3, 255])),
        blank
    );
    assert_eq!(
        marks_alpha(|marks| marks.ring([8.0, 8.0], 8.0, 0.0, [1, 2, 3, 255])),
        blank
    );
    assert_eq!(
        marks_alpha(|marks| marks.thick_line([4.0, 4.0], [4.0, 4.0], 3.0, [1, 2, 3, 255])),
        blank
    );
    assert_eq!(
        marks_alpha(|marks| marks.thick_line([2.0, 4.0], [9.0, 4.0], 0.0, [1, 2, 3, 255])),
        blank
    );
}
