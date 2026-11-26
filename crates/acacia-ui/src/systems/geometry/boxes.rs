use acacia_ui_style::{BackgroundBox, ComputedStyle, LengthPercentage, Sides};

use super::resolve_lp;

/// A box a background paints inside, with the corner radii its contour carries.
///
/// `background-clip` names one of the three boxes CSS gives every element, and
/// clipping to it here is geometry rather than a scissor: the background colour
/// is one rounded rect and the background image is one quad, so emitting both
/// at the named box *is* the clip. A scissor could not do it -- it is
/// axis-aligned, and would square off every rounded corner it cut.
pub(crate) struct PaintedBox {
    pub(crate) rect: acacia_ui_layout::LayoutResult,
    pub(crate) corner_radii: [f32; 4],
}

/// The box `style`'s background paints inside, given its border box.
///
/// The insets come from the computed style with the same per-axis basis
/// paint's `emit_borders_to_geo` resolves the painted border with, so the
/// clipped background meets the inner edge of the border exactly instead of
/// missing it by whatever a second basis would have produced.
pub(crate) fn background_paint_box(
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    corner_radii: [f32; 4],
) -> PaintedBox {
    let border = sides_px(&style.border_width, layout.width, layout.height);
    let inset = match style.background_clip {
        BackgroundBox::BorderBox => [0.0; 4],
        BackgroundBox::PaddingBox => border,
        BackgroundBox::ContentBox => {
            let padding = sides_px(&style.padding, layout.width, layout.height);
            [
                border[0] + padding[0],
                border[1] + padding[1],
                border[2] + padding[2],
                border[3] + padding[3],
            ]
        }
    };
    inset_box(layout, corner_radii, inset)
}

/// Resolve four sides to pixels: top and bottom against the box's height, left
/// and right against its width.
///
/// One definition of that basis, shared by the border ring and by the boxes a
/// background is clipped to, so a clipped background can never land somewhere
/// the border it meets did not expect.
pub(crate) fn sides_px(sides: &Sides<LengthPercentage>, w: f32, h: f32) -> [f32; 4] {
    [
        resolve_lp(&sides.top, h).max(0.0),
        resolve_lp(&sides.right, w).max(0.0),
        resolve_lp(&sides.bottom, h).max(0.0),
        resolve_lp(&sides.left, w).max(0.0),
    ]
}

/// Shrink a box by per-side insets `[top, right, bottom, left]`, reducing each
/// corner radius by the larger of the two sides that meet at it.
///
/// That reduction is the shader's own inner-rect rule, which is what keeps a
/// `padding-box` background flush against the inside of the border ring painted
/// over it. A radius never goes below zero, so a corner whose inset outruns it
/// simply squares off, and an inset that outruns the box collapses that axis to
/// zero rather than inverting it.
fn inset_box(
    layout: &acacia_ui_layout::LayoutResult,
    corner_radii: [f32; 4],
    [top, right, bottom, left]: [f32; 4],
) -> PaintedBox {
    let reduce = |radius: f32, a: f32, b: f32| (radius - a.max(b)).max(0.0);
    PaintedBox {
        rect: acacia_ui_layout::LayoutResult {
            x: layout.x + left,
            y: layout.y + top,
            width: (layout.width - left - right).max(0.0),
            height: (layout.height - top - bottom).max(0.0),
        },
        corner_radii: [
            reduce(corner_radii[0], top, left),
            reduce(corner_radii[1], top, right),
            reduce(corner_radii[2], bottom, right),
            reduce(corner_radii[3], bottom, left),
        ],
    }
}
