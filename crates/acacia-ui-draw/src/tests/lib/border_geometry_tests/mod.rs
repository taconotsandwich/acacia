use std::collections::HashMap;

use super::*;
use acacia_core::Color;
use acacia_ui_paint::{UIBorderStyle, UIRectBorder};
use acacia_ui_style::{BorderStyle, Corners, Sides};

fn opaque(r: f32, g: f32, b: f32) -> Color {
    Color::new(r, g, b, 1.0)
}

fn px(v: f32) -> LengthPercentage {
    LengthPercentage::Px(v)
}

#[test]
fn per_side_widths_and_colors_emit_one_ring_with_rect_border_descriptor() {
    let style = ComputedStyle {
        border_width: Sides {
            top: px(1.0),
            right: px(2.0),
            bottom: px(3.0),
            left: px(4.0),
        },
        border_style: Sides::all(BorderStyle::Solid),
        border_color: Sides {
            top: opaque(1.0, 0.0, 0.0),
            right: opaque(0.0, 1.0, 0.0),
            bottom: opaque(0.0, 0.0, 1.0),
            left: opaque(1.0, 1.0, 0.0),
        },
        ..Default::default()
    };

    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    emit_borders_to_geo(
        &style,
        0.0,
        0.0,
        100.0,
        50.0,
        100.0,
        1.0,
        [0.0; 4],
        &mut rects,
        &mut borders,
    );

    assert_eq!(rects.len(), 1);
    let ring = rects[0];
    assert_eq!(ring.position, [0.0, 0.0]);
    assert_eq!(ring.size, [100.0, 50.0]);
    assert_eq!(ring.corner_radii, [0.0; 4]);
    assert_eq!(ring.border_widths, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(
        borders.get(&0),
        Some(&UIRectBorder::per_side(
            [
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0],
                [1.0, 1.0, 0.0, 1.0],
            ],
            [UIBorderStyle::Solid; 4],
        ))
    );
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
        border_style: Sides::all(BorderStyle::Solid),
        border_color: Sides::all(opaque(0.2, 0.4, 0.6)),
        ..Default::default()
    };

    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    let radii = [10.0, 12.0, 14.0, 16.0];
    emit_borders_to_geo(
        &style,
        5.0,
        7.0,
        100.0,
        80.0,
        100.0,
        1.0,
        radii,
        &mut rects,
        &mut borders,
    );

    assert_eq!(rects.len(), 1);
    assert!(borders.is_empty());
    let ring = rects[0];
    assert_eq!(ring.position, [5.0, 7.0]);
    assert_eq!(ring.size, [100.0, 80.0]);
    assert_eq!(ring.color, [0.2, 0.4, 0.6, 1.0]);
    assert_eq!(ring.corner_radii, radii);
    assert_eq!(ring.border_widths, [2.0, 4.0, 6.0, 8.0]);
}

#[test]
fn rounded_ring_zeroes_transparent_side_widths() {
    let color = opaque(0.2, 0.4, 0.6);
    let mut transparent = color;
    transparent = acacia_core::engine::color(transparent.r(), transparent.g(), transparent.b(), 0.0);
    let style = ComputedStyle {
        border_width: Sides::all(px(4.0)),
        border_style: Sides::all(BorderStyle::Solid),
        border_color: Sides {
            top: color,
            right: transparent,
            bottom: color,
            left: transparent,
        },
        ..Default::default()
    };

    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    emit_borders_to_geo(
        &style,
        0.0,
        0.0,
        100.0,
        50.0,
        100.0,
        1.0,
        [8.0; 4],
        &mut rects,
        &mut borders,
    );

    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].border_widths, [4.0, 0.0, 4.0, 0.0]);
}

#[test]
fn mixed_colour_rounded_border_uses_single_ring_and_preserves_radii() {
    let style = ComputedStyle {
        border_width: Sides::all(px(2.0)),
        border_style: Sides::all(BorderStyle::Solid),
        border_color: Sides {
            top: opaque(1.0, 0.0, 0.0),
            right: opaque(0.0, 1.0, 0.0),
            bottom: opaque(1.0, 0.0, 0.0),
            left: opaque(0.0, 1.0, 0.0),
        },
        ..Default::default()
    };

    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    emit_borders_to_geo(
        &style,
        0.0,
        0.0,
        40.0,
        40.0,
        40.0,
        1.0,
        [8.0; 4],
        &mut rects,
        &mut borders,
    );

    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].corner_radii, [8.0; 4]);
    assert_eq!(rects[0].border_widths, [2.0; 4]);
    assert!(borders.contains_key(&0));
}

#[test]
fn border_style_none_and_hidden_zero_painted_border_and_border_image_suppresses_border() {
    let none_style = ComputedStyle {
        border_width: Sides::all(px(6.0)),
        border_style: Sides::all(BorderStyle::None),
        border_color: Sides::all(opaque(1.0, 0.0, 0.0)),
        ..Default::default()
    };
    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    emit_borders_to_geo(
        &none_style,
        0.0,
        0.0,
        40.0,
        40.0,
        40.0,
        1.0,
        [0.0; 4],
        &mut rects,
        &mut borders,
    );
    assert!(rects.is_empty());

    let hidden_style = ComputedStyle {
        border_style: Sides {
            top: BorderStyle::Hidden,
            right: BorderStyle::Dotted,
            bottom: BorderStyle::Dashed,
            left: BorderStyle::Double,
        },
        ..none_style.clone()
    };
    emit_borders_to_geo(
        &hidden_style,
        0.0,
        0.0,
        40.0,
        40.0,
        40.0,
        1.0,
        [0.0; 4],
        &mut rects,
        &mut borders,
    );
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].border_widths, [0.0, 6.0, 6.0, 6.0]);
    assert_eq!(
        borders[&0].styles,
        [
            UIBorderStyle::None,
            UIBorderStyle::Dotted,
            UIBorderStyle::Dashed,
            UIBorderStyle::Double,
        ]
    );

    let mut image_style = hidden_style;
    image_style.border_image.source = "frame.png".to_owned();
    rects.clear();
    borders.clear();
    emit_borders_to_geo(
        &image_style,
        0.0,
        0.0,
        40.0,
        40.0,
        40.0,
        1.0,
        [0.0; 4],
        &mut rects,
        &mut borders,
    );
    assert!(rects.is_empty());
}

#[test]
fn opacity_scales_border_alpha_and_rect_border_colors() {
    let style = ComputedStyle {
        border_width: Sides::all(px(2.0)),
        border_style: Sides {
            top: BorderStyle::Dashed,
            ..Sides::all(BorderStyle::Solid)
        },
        border_color: Sides::all(opaque(1.0, 1.0, 1.0)),
        ..Default::default()
    };
    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    emit_borders_to_geo(
        &style,
        0.0,
        0.0,
        20.0,
        20.0,
        20.0,
        0.5,
        [4.0; 4],
        &mut rects,
        &mut borders,
    );
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].color[3], 0.5);
    assert_eq!(borders[&0].colors[0][3], 0.5);
}

#[test]
fn zero_width_and_transparent_border_emit_nothing() {
    let zero = ComputedStyle {
        border_width: Sides::all(px(0.0)),
        border_style: Sides::all(BorderStyle::Solid),
        ..Default::default()
    };
    let mut rects = Vec::new();
    let mut borders = HashMap::new();
    emit_borders_to_geo(
        &zero,
        0.0,
        0.0,
        20.0,
        20.0,
        20.0,
        1.0,
        [4.0; 4],
        &mut rects,
        &mut borders,
    );
    assert!(rects.is_empty());

    let transparent = ComputedStyle {
        border_width: Sides::all(px(2.0)),
        border_style: Sides::all(BorderStyle::Solid),
        border_color: Sides::all(Color::new(0.0, 0.0, 0.0, 0.0)),
        ..Default::default()
    };
    emit_borders_to_geo(
        &transparent,
        0.0,
        0.0,
        20.0,
        20.0,
        20.0,
        1.0,
        [4.0; 4],
        &mut rects,
        &mut borders,
    );
    assert!(rects.is_empty());
}

#[test]
fn constrained_radii_within_box_are_unchanged() {
    let corners = Corners {
        top_left: px(4.0),
        top_right: px(6.0),
        bottom_right: px(8.0),
        bottom_left: px(10.0),
    };
    let style = ComputedStyle {
        border_radius: corners.clone(),
        border_radius_y: corners,
        ..Default::default()
    };
    let radii = constrained_corner_radii(&style, 100.0, 100.0);
    assert_eq!(radii, [4.0, 6.0, 8.0, 10.0]);
}

#[test]
fn constrained_radii_scale_by_single_factor_on_horizontal_overlap() {
    let style = ComputedStyle {
        border_radius: Corners::all(px(60.0)),
        border_radius_y: Corners::all(px(60.0)),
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
    let style = ComputedStyle {
        border_radius: Corners::all(px(30.0)),
        border_radius_y: Corners::all(px(30.0)),
        ..Default::default()
    };
    let radii = constrained_corner_radii(&style, 200.0, 40.0);
    let expected = 30.0 * (40.0f32 / 60.0);
    for r in radii {
        assert!((r - expected).abs() < 1e-4, "got {r}, expected {expected}");
    }
}

#[test]
fn constrained_elliptical_radii_percent_resolves_rx_against_width_and_ry_against_height() {
    let style = ComputedStyle {
        border_radius: Corners::all(LengthPercentage::Percent(50.0)),
        border_radius_y: Corners::all(LengthPercentage::Percent(50.0)),
        ..Default::default()
    };
    let radii = constrained_elliptical_corner_radii(&style, 200.0, 100.0);
    assert_eq!(radii, [[100.0, 50.0]; 4]);
}
