use super::resolve_lp;
use super::stacking::{establishes_abs_containing_block, establishes_fixed_containing_block};
use crate::mounted::MountedDom;
use acacia_ui_layout::LayoutTree;
use acacia_ui_style::{BackgroundBox, ComputedStyle, LengthPercentage, Position, Sides};

/// A box a surface paints inside, with the corner radii its contour carries.
///
/// `background-clip` / `background-origin` / `content-box` name one of the
/// three boxes CSS gives every element, and clipping or sizing to it keeps a
/// fill flush inside whatever sits around it instead of under or over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintedBox {
    pub rect: acacia_core::Rect,
    pub corner_radii: [f32; 4],
    pub elliptical_radii: [[f32; 2]; 4],
}

impl PaintedBox {
    /// Whether any corner carries distinct horizontal and vertical radii.
    pub fn has_elliptical_radii(&self) -> bool {
        has_elliptical_radii(self.elliptical_radii)
    }
}

/// Whether any corner carries distinct horizontal and vertical radii.
pub fn has_elliptical_radii(radii: [[f32; 2]; 4]) -> bool {
    radii.iter().any(|&[rx, ry]| (rx - ry).abs() > 1e-4)
}

/// Whether any corner has positive rounding along both axes.
pub fn has_nonzero_radii(radii: [[f32; 2]; 4]) -> bool {
    radii.iter().any(|&[rx, ry]| rx > 0.0 && ry > 0.0)
}

/// Collapse elliptical `[rx, ry]` radii to a scalar per-corner radius that
/// strictly encloses the elliptical curve (`rx.min(ry)`).
pub fn scalar_corner_radii(radii: [[f32; 2]; 4]) -> [f32; 4] {
    radii.map(|[rx, ry]| rx.min(ry))
}

/// Box `style` names by `which` (`border-box`, `padding-box`, or `content-box`),
/// resolving `%` padding and `%` borders against containing-block width `cb_width`.
pub fn paint_box(style: &ComputedStyle, which: BackgroundBox, layout: &acacia_core::Rect, cb_width: f32) -> PaintedBox {
    let elliptical_radii = constrained_elliptical_corner_radii(style, layout.width, layout.height);
    let border = effective_border_widths(style, cb_width);
    let inset = match which {
        BackgroundBox::BorderBox => [0.0; 4],
        BackgroundBox::PaddingBox => border,
        BackgroundBox::ContentBox => {
            let padding = sides_px(&style.padding, cb_width);
            [
                border[0] + padding[0],
                border[1] + padding[1],
                border[2] + padding[2],
                border[3] + padding[3],
            ]
        }
    };
    inset_elliptical_box(layout, elliptical_radii, inset)
}

/// The box `style`'s background colour paints inside (determined by the
/// bottom-most background layer's `background-clip`), given its border box
/// and containing-block width `cb_width`.
pub fn background_paint_box(style: &ComputedStyle, layout: &acacia_core::Rect, cb_width: f32) -> PaintedBox {
    let bottom_layer = style.background_image.len().saturating_sub(1);
    let clip = if style.background_clip.is_empty() {
        BackgroundBox::default()
    } else {
        style.background_clip[bottom_layer % style.background_clip.len()]
    };
    paint_box(style, clip, layout, cb_width)
}

/// Padding box of `style` at `layout`, inset by effective painted border widths.
pub fn padding_paint_box(style: &ComputedStyle, layout: &acacia_core::Rect, cb_width: f32) -> PaintedBox {
    paint_box(style, BackgroundBox::PaddingBox, layout, cb_width)
}

/// Content box of `style` at `layout`, inset by effective borders and padding.
pub fn content_paint_box(style: &ComputedStyle, layout: &acacia_core::Rect, cb_width: f32) -> PaintedBox {
    paint_box(style, BackgroundBox::ContentBox, layout, cb_width)
}

/// Resolve all four sides `[top, right, bottom, left]` in pixels against
/// containing-block width `cb_width` (per CSS percentage padding rules).
pub fn sides_px(sides: &Sides<LengthPercentage>, cb_width: f32) -> [f32; 4] {
    [
        resolve_lp(&sides.top, cb_width).max(0.0),
        resolve_lp(&sides.right, cb_width).max(0.0),
        resolve_lp(&sides.bottom, cb_width).max(0.0),
        resolve_lp(&sides.left, cb_width).max(0.0),
    ]
}

/// Effective painted border widths `[top, right, bottom, left]` in pixels:
/// sides whose `border-*-style` is `none` or `hidden` collapse to `0.0`.
pub fn effective_border_widths(style: &ComputedStyle, cb_width: f32) -> [f32; 4] {
    let raw = sides_px(&style.border_width, cb_width);
    let styles = [
        style.border_style.top,
        style.border_style.right,
        style.border_style.bottom,
        style.border_style.left,
    ];
    [
        if styles[0].draws() { raw[0] } else { 0.0 },
        if styles[1].draws() { raw[1] } else { 0.0 },
        if styles[2].draws() { raw[2] } else { 0.0 },
        if styles[3].draws() { raw[3] } else { 0.0 },
    ]
}

/// Resolve `[top_left, top_right, bottom_right, bottom_left]` elliptical corner
/// radii (`[rx, ry]`), resolving horizontal `%` against `w` and vertical `%`
/// against `h`, then applying the CSS border-radius overlap constraint.
pub fn constrained_elliptical_corner_radii(style: &ComputedStyle, w: f32, h: f32) -> [[f32; 2]; 4] {
    let raw = [
        [
            resolve_lp(&style.border_radius.top_left, w),
            resolve_lp(&style.border_radius_y.top_left, h),
        ],
        [
            resolve_lp(&style.border_radius.top_right, w),
            resolve_lp(&style.border_radius_y.top_right, h),
        ],
        [
            resolve_lp(&style.border_radius.bottom_right, w),
            resolve_lp(&style.border_radius_y.bottom_right, h),
        ],
        [
            resolve_lp(&style.border_radius.bottom_left, w),
            resolve_lp(&style.border_radius_y.bottom_left, h),
        ],
    ];
    acacia_ui_paint::clip::constrain_corner_radii(raw, w, h)
}

/// Scalar constrained corner radii (`rx.min(ry)`) for primitives whose GPU
/// instance carries one radius per corner.
pub fn constrained_corner_radii(style: &ComputedStyle, w: f32, h: f32) -> [f32; 4] {
    scalar_corner_radii(constrained_elliptical_corner_radii(style, w, h))
}

/// Shrink `layout` by `[top, right, bottom, left]` edges and reduce each
/// elliptical corner radius along its horizontal and vertical edge thicknesses.
pub fn inset_elliptical_box(
    layout: &acacia_core::Rect,
    corner_radii: [[f32; 2]; 4],
    [top, right, bottom, left]: [f32; 4],
) -> PaintedBox {
    let elliptical_radii = [
        [
            (corner_radii[0][0] - left).max(0.0),
            (corner_radii[0][1] - top).max(0.0),
        ],
        [
            (corner_radii[1][0] - right).max(0.0),
            (corner_radii[1][1] - top).max(0.0),
        ],
        [
            (corner_radii[2][0] - right).max(0.0),
            (corner_radii[2][1] - bottom).max(0.0),
        ],
        [
            (corner_radii[3][0] - left).max(0.0),
            (corner_radii[3][1] - bottom).max(0.0),
        ],
    ];
    PaintedBox {
        rect: acacia_core::Rect {
            x: layout.x + left,
            y: layout.y + top,
            width: (layout.width - left - right).max(0.0),
            height: (layout.height - top - bottom).max(0.0),
        },
        corner_radii: scalar_corner_radii(elliptical_radii),
        elliptical_radii,
    }
}

/// Containing-block width for percentage padding/border resolution on `idx`.
pub fn containing_block_width(view: MountedDom<'_>, layout_tree: &LayoutTree, idx: u32, fallback_width: f32) -> f32 {
    containing_block_width_from_parent(view, layout_tree, view.parent(idx), view.style(idx), fallback_width)
}

/// Containing-block width for a generated pseudo-element owned by `owner`.
pub fn generated_containing_block_width(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    owner: u32,
    style: &ComputedStyle,
    fallback_width: f32,
) -> f32 {
    containing_block_width_from_parent(view, layout_tree, Some(owner), style, fallback_width)
}

fn containing_block_width_from_parent(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    first_parent: Option<u32>,
    style: &ComputedStyle,
    fallback_width: f32,
) -> f32 {
    let root_width = view
        .live_node(view.root())
        .and_then(|node| node.state().taffy_node)
        .map_or(fallback_width, |node| layout_tree.layout(node).width);

    let mut cursor = first_parent;
    match style.position {
        Position::Fixed => {
            while let Some(anc) = cursor {
                if establishes_fixed_containing_block(view.style(anc))
                    && let Some(node) = view.live_node(anc).and_then(|n| n.state().taffy_node)
                {
                    let anc_cb = containing_block_width(view, layout_tree, anc, root_width);
                    let bw = effective_border_widths(view.style(anc), anc_cb);
                    return (layout_tree.layout(node).width - bw[1] - bw[3]).max(0.0);
                }
                cursor = view.parent(anc);
            }
            root_width
        }
        Position::Absolute => {
            while let Some(anc) = cursor {
                if establishes_abs_containing_block(view.style(anc))
                    && let Some(node) = view.live_node(anc).and_then(|n| n.state().taffy_node)
                {
                    let anc_cb = containing_block_width(view, layout_tree, anc, root_width);
                    let bw = effective_border_widths(view.style(anc), anc_cb);
                    return (layout_tree.layout(node).width - bw[1] - bw[3]).max(0.0);
                }
                cursor = view.parent(anc);
            }
            root_width
        }
        Position::Static | Position::Relative | Position::Sticky => {
            while let Some(anc) = cursor {
                if let Some(node) = view.live_node(anc).and_then(|n| n.state().taffy_node) {
                    return layout_tree.content_box(node).0;
                }
                cursor = view.parent(anc);
            }
            fallback_width
        }
    }
}
