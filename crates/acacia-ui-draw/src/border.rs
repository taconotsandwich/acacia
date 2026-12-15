//! CSS `border-*-width`, `border-*-style`, and `border-*-color` emission.

use std::collections::HashMap;

use acacia_ui_paint::{UIBorderStyle, UIRectBorder, UIRectInstance};
use acacia_ui_style::{BorderStyle, ComputedStyle};

use super::srgb_rgba;
use acacia_ui_mount::systems::geometry::boxes::effective_border_widths;

pub(super) const fn paint_border_style(style: BorderStyle) -> UIBorderStyle {
    match style {
        BorderStyle::None | BorderStyle::Hidden => UIBorderStyle::None,
        BorderStyle::Solid => UIBorderStyle::Solid,
        BorderStyle::Dotted => UIBorderStyle::Dotted,
        BorderStyle::Dashed => UIBorderStyle::Dashed,
        BorderStyle::Double => UIBorderStyle::Double,
    }
}

/// Emit the element's border ring into `rects` (and `rect_borders` whenever
/// per-side styles are non-solid or active sides have distinct colours).
///
/// Sides with `border-*-style: none | hidden` collapse to `0.0` effective
/// width, and setting `border-image-source` suppresses normal borders.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_borders_to_geo(
    style: &ComputedStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cb_width: f32,
    opacity: f32,
    corner_radii: [f32; 4],
    rects: &mut Vec<UIRectInstance>,
    rect_borders: &mut HashMap<usize, UIRectBorder>,
) {
    if !style.border_image.source.is_empty() || w <= 0.0 || h <= 0.0 || opacity <= 0.0 {
        return;
    }

    let raw_widths = effective_border_widths(style, cb_width);
    let styles = [
        paint_border_style(style.border_style.top),
        paint_border_style(style.border_style.right),
        paint_border_style(style.border_style.bottom),
        paint_border_style(style.border_style.left),
    ];

    let bc = &style.border_color;
    let colors = [
        srgb_rgba(bc.top, opacity),
        srgb_rgba(bc.right, opacity),
        srgb_rgba(bc.bottom, opacity),
        srgb_rgba(bc.left, opacity),
    ];

    let mut visible_widths = [0.0_f32; 4];
    let mut uniform_color: Option<[f32; 4]> = None;
    let mut all_uniform_color = true;
    let mut all_solid = true;
    for i in 0..4 {
        if raw_widths[i] <= 0.0 || styles[i] == UIBorderStyle::None || colors[i][3] <= 0.0 {
            continue;
        }
        visible_widths[i] = raw_widths[i];
        if styles[i] != UIBorderStyle::Solid {
            all_solid = false;
        }
        match uniform_color {
            None => uniform_color = Some(colors[i]),
            Some(existing) if existing == colors[i] => {}
            Some(_) => all_uniform_color = false,
        }
    }

    let Some(base_color) = uniform_color else {
        return;
    };

    let index = rects.len();
    rects.push(UIRectInstance::border_ring(
        [x, y],
        [w, h],
        base_color,
        corner_radii,
        visible_widths,
    ));
    if !all_uniform_color || !all_solid {
        rect_borders.insert(index, UIRectBorder::per_side(colors, styles));
    }
}
