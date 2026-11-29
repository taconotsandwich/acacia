use super::*;
use acacia_ui_style::{Color, Corners, Sides};

fn opaque(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

fn px(v: f32) -> LengthPercentage {
    LengthPercentage::Px(v)
}

#[test]
fn per_side_widths_and_colors_paint_as_four_squared_edges() {
    let style = ComputedStyle {
        border_width: Sides {
            top: px(1.0),
            right: px(2.0),
            bottom: px(3.0),
            left: px(4.0),
        },
        border_color: Sides {
            top: opaque(1.0, 0.0, 0.0),
            right: opaque(0.0, 1.0, 0.0),
            bottom: opaque(0.0, 0.0, 1.0),
            left: opaque(1.0, 1.0, 0.0),
        },
        ..Default::default()
    };

    let mut rects = Vec::new();
    emit_borders_to_geo(&style, 0.0, 0.0, 100.0, 50.0, 1.0, [0.0; 4], &mut rects);

    // No radius, differing colours -> four per-side edge rects (top, bottom,
    // left, right), each carrying its own colour and squared corners.
    assert_eq!(rects.len(), 4);

    let top = rects[0];
    assert_eq!(top.position, [0.0, 0.0]);
    assert_eq!(top.size, [100.0, 1.0]);
    assert_eq!(top.color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(top.corner_radii, [0.0; 4]);
    assert_eq!(top.border_widths, [0.0; 4]);

    let bottom = rects[1];
    assert_eq!(bottom.position, [0.0, 47.0]);
    assert_eq!(bottom.size, [100.0, 3.0]);
    assert_eq!(bottom.color, [0.0, 0.0, 1.0, 1.0]);

    // Left/right fill the inner height (50 - 1 - 3 = 46) between top/bottom.
    let left = rects[2];
    assert_eq!(left.position, [0.0, 1.0]);
    assert_eq!(left.size, [4.0, 46.0]);
    assert_eq!(left.color, [1.0, 1.0, 0.0, 1.0]);

    let right = rects[3];
    assert_eq!(right.position, [98.0, 1.0]);
    assert_eq!(right.size, [2.0, 46.0]);
    assert_eq!(right.color, [0.0, 1.0, 0.0, 1.0]);
}

#[test]
fn uniform_colour_rounded_border_is_one_ring_with_per_side_widths() {
    let style = ComputedStyle {
        border_width: Sides {
            top: px(2.0),
            right: px(4.0),
            bottom: px(6.0),
            left: px(8.0),
        },
        border_color: Sides::all(opaque(0.2, 0.4, 0.6)),
        ..Default::default()
    };

    let mut rects = Vec::new();
    let radii = [10.0, 12.0, 14.0, 16.0];
    emit_borders_to_geo(&style, 5.0, 7.0, 100.0, 80.0, 1.0, radii, &mut rects);

    assert_eq!(rects.len(), 1);
    let ring = rects[0];
    assert_eq!(ring.position, [5.0, 7.0]);
    assert_eq!(ring.size, [100.0, 80.0]);
    assert_eq!(
        ring.color,
        acacia_ui_paint::srgb_to_linear([0.2, 0.4, 0.6, 1.0])
    );
    // Outer radii preserved per corner; per-side widths reach the shader.
    assert_eq!(ring.corner_radii, radii);
    assert_eq!(ring.border_widths, [2.0, 4.0, 6.0, 8.0]);
}

#[test]
fn rounded_ring_zeroes_transparent_side_widths() {
    let color = opaque(0.2, 0.4, 0.6);
    let mut transparent = color;
    transparent.a = 0.0;
    let style = ComputedStyle {
        border_width: Sides::all(px(4.0)),
        border_color: Sides {
            top: color,
            right: transparent,
            bottom: color,
            left: transparent,
        },
        ..Default::default()
    };

    let mut rects = Vec::new();
    emit_borders_to_geo(&style, 0.0, 0.0, 100.0, 50.0, 1.0, [8.0; 4], &mut rects);

    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].border_widths, [4.0, 0.0, 4.0, 0.0]);
}

#[test]
fn mixed_colour_rounded_border_falls_back_to_squared_edges() {
    let style = ComputedStyle {
        border_width: Sides::all(px(2.0)),
        border_color: Sides {
            top: opaque(1.0, 0.0, 0.0),
            right: opaque(0.0, 1.0, 0.0),
            bottom: opaque(1.0, 0.0, 0.0),
            left: opaque(0.0, 1.0, 0.0),
        },
        ..Default::default()
    };

    let mut rects = Vec::new();
    emit_borders_to_geo(&style, 0.0, 0.0, 40.0, 40.0, 1.0, [8.0; 4], &mut rects);

    // Differing colours can't be a single ring; documented v1 approximation
    // renders squared per-side edges.
    assert_eq!(rects.len(), 4);
    assert!(rects.iter().all(|r| r.corner_radii == [0.0; 4]));
    assert!(rects.iter().all(|r| r.border_widths == [0.0; 4]));
}

#[test]
fn opacity_scales_border_alpha() {
    let style = ComputedStyle {
        border_width: Sides::all(px(2.0)),
        border_color: Sides::all(opaque(1.0, 1.0, 1.0)),
        ..Default::default()
    };
    let mut rects = Vec::new();
    emit_borders_to_geo(&style, 0.0, 0.0, 20.0, 20.0, 0.5, [4.0; 4], &mut rects);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].color[3], 0.5);
}

#[test]
fn zero_width_border_emits_nothing() {
    let style = ComputedStyle {
        border_width: Sides::all(px(0.0)),
        ..Default::default()
    };
    let mut rects = Vec::new();
    emit_borders_to_geo(&style, 0.0, 0.0, 20.0, 20.0, 1.0, [4.0; 4], &mut rects);
    assert!(rects.is_empty());
}

#[test]
fn fully_transparent_border_colour_emits_nothing() {
    let style = ComputedStyle {
        border_width: Sides::all(px(2.0)),
        border_color: Sides::all(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }),
        ..Default::default()
    };
    let mut rects = Vec::new();
    emit_borders_to_geo(&style, 0.0, 0.0, 20.0, 20.0, 1.0, [4.0; 4], &mut rects);
    assert!(rects.is_empty());
}

#[test]
fn constrained_radii_within_box_are_unchanged() {
    let style = ComputedStyle {
        border_radius: Corners {
            top_left: px(4.0),
            top_right: px(6.0),
            bottom_right: px(8.0),
            bottom_left: px(10.0),
        },
        ..Default::default()
    };
    let radii = constrained_corner_radii(&style, 100.0, 100.0);
    assert_eq!(radii, [4.0, 6.0, 8.0, 10.0]);
}

#[test]
fn constrained_radii_scale_by_single_factor_on_horizontal_overlap() {
    // Top edge: tl + tr = 120 > width 100 -> factor 100/120 applied to all.
    let style = ComputedStyle {
        border_radius: Corners::all(px(60.0)),
        ..Default::default()
    };
    let radii = constrained_corner_radii(&style, 100.0, 100.0);
    let expected = 60.0 * (100.0f32 / 120.0);
    for r in radii {
        assert!((r - expected).abs() < 1e-4, "got {r}, expected {expected}");
    }
}

#[test]
fn constrained_radii_scale_uses_the_tightest_edge() {
    // No horizontal overflow (width 200) but height 40 forces the vertical
    // edges to scale: tl + bl = 60 > 40 -> factor 40/60.
    let style = ComputedStyle {
        border_radius: Corners::all(px(30.0)),
        ..Default::default()
    };
    let radii = constrained_corner_radii(&style, 200.0, 40.0);
    let expected = 30.0 * (40.0f32 / 60.0);
    for r in radii {
        assert!((r - expected).abs() < 1e-4, "got {r}, expected {expected}");
    }
}

#[test]
fn constrained_radii_percent_resolves_against_width() {
    // 10% of width 200 = 20 per corner; box tall enough that none overflow.
    let style = ComputedStyle {
        border_radius: Corners::all(LengthPercentage::Percent(10.0)),
        ..Default::default()
    };
    let radii = constrained_corner_radii(&style, 200.0, 200.0);
    assert_eq!(radii, [20.0, 20.0, 20.0, 20.0]);
}
