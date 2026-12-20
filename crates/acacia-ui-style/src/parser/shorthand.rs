use super::*;

mod border;
mod font;
mod layout;
mod paint;

pub(crate) use border::{parse_border_image_slice, parse_border_image_width};

/// Expands one shorthand declaration into the canonical longhands it sets.
pub(crate) type ShorthandExpander = for<'i> fn(&mut Parser<'i>) -> Result<Vec<CssProperty>, ()>;

/// One shorthand: its authored name, the expansion that replaces it, and the
/// longhands that expansion writes.
pub(crate) struct Shorthand {
    /// The authored CSS name.
    pub(crate) name: &'static str,
    /// Expands one declaration into the canonical longhands it sets.
    pub(crate) expand: ShorthandExpander,
    /// The longhands `expand` writes, by CSS name, in the order the cascade
    /// applies them. Pinned against the expansion by test.
    pub(crate) longhands: &'static [&'static str],
}

/// Every shorthand this runtime parses, with the expansion that replaces it.
///
/// This is the only list of shorthand names. A shorthand is expanded before the
/// cascade, so it has no stable identifier and is never a runtime mutation
/// target.
pub(crate) const SHORTHANDS: &[Shorthand] = &[
    Shorthand {
        name: "all",
        expand: expand_all,
        longhands: &[],
    },
    Shorthand {
        name: "flex",
        expand: layout::expand_flex,
        longhands: &["flex-grow", "flex-shrink", "flex-basis"],
    },
    Shorthand {
        name: "flex-flow",
        expand: layout::expand_flex_flow,
        longhands: &["flex-direction", "flex-wrap"],
    },
    Shorthand {
        name: "gap",
        expand: layout::expand_gap,
        longhands: &["row-gap", "column-gap"],
    },
    Shorthand {
        name: "grid-gap",
        expand: layout::expand_gap,
        longhands: &["row-gap", "column-gap"],
    },
    Shorthand {
        name: "grid-row-gap",
        expand: layout::expand_grid_row_gap,
        longhands: &["row-gap"],
    },
    Shorthand {
        name: "grid-column-gap",
        expand: layout::expand_grid_column_gap,
        longhands: &["column-gap"],
    },
    Shorthand {
        name: "place-items",
        expand: layout::expand_place_items,
        longhands: &["align-items", "justify-items"],
    },
    Shorthand {
        name: "place-content",
        expand: layout::expand_place_content,
        longhands: &["align-content", "justify-content"],
    },
    Shorthand {
        name: "place-self",
        expand: layout::expand_place_self,
        longhands: &["align-self", "justify-self"],
    },
    Shorthand {
        name: "grid",
        expand: layout::expand_grid,
        longhands: &[
            "grid-template-rows",
            "grid-template-columns",
            "grid-template-areas",
            "grid-auto-flow",
            "grid-auto-rows",
            "grid-auto-columns",
        ],
    },
    Shorthand {
        name: "grid-template",
        expand: layout::expand_grid_template,
        longhands: &["grid-template-rows", "grid-template-columns", "grid-template-areas"],
    },
    Shorthand {
        name: "grid-area",
        expand: layout::expand_grid_area,
        longhands: &["grid-row-start", "grid-column-start", "grid-row-end", "grid-column-end"],
    },
    Shorthand {
        name: "grid-column",
        expand: layout::expand_grid_column,
        longhands: &["grid-column-start", "grid-column-end"],
    },
    Shorthand {
        name: "grid-row",
        expand: layout::expand_grid_row,
        longhands: &["grid-row-start", "grid-row-end"],
    },
    Shorthand {
        name: "container",
        expand: layout::expand_container,
        longhands: &["container-name", "container-type"],
    },
    Shorthand {
        name: "overflow",
        expand: layout::expand_overflow,
        longhands: &["overflow-x", "overflow-y"],
    },
    Shorthand {
        name: "overscroll-behavior",
        expand: layout::expand_overscroll_behavior,
        longhands: &["overscroll-behavior-x", "overscroll-behavior-y"],
    },
    Shorthand {
        name: "interest-delay",
        expand: layout::expand_interest_delay,
        longhands: &["interest-delay-start", "interest-delay-end"],
    },
    Shorthand {
        name: "inline-size",
        expand: layout::expand_inline_size,
        longhands: &["width"],
    },
    Shorthand {
        name: "block-size",
        expand: layout::expand_block_size,
        longhands: &["height"],
    },
    Shorthand {
        name: "min-inline-size",
        expand: layout::expand_min_inline_size,
        longhands: &["min-width"],
    },
    Shorthand {
        name: "max-inline-size",
        expand: layout::expand_max_inline_size,
        longhands: &["max-width"],
    },
    Shorthand {
        name: "min-block-size",
        expand: layout::expand_min_block_size,
        longhands: &["min-height"],
    },
    Shorthand {
        name: "max-block-size",
        expand: layout::expand_max_block_size,
        longhands: &["max-height"],
    },
    Shorthand {
        name: "margin",
        expand: layout::expand_margin,
        longhands: &["margin-top", "margin-right", "margin-bottom", "margin-left"],
    },
    Shorthand {
        name: "margin-inline",
        expand: layout::expand_margin_inline,
        longhands: &["margin-left", "margin-right"],
    },
    Shorthand {
        name: "margin-inline-start",
        expand: layout::expand_margin_inline_start,
        longhands: &["margin-left"],
    },
    Shorthand {
        name: "margin-inline-end",
        expand: layout::expand_margin_inline_end,
        longhands: &["margin-right"],
    },
    Shorthand {
        name: "margin-block",
        expand: layout::expand_margin_block,
        longhands: &["margin-top", "margin-bottom"],
    },
    Shorthand {
        name: "margin-block-start",
        expand: layout::expand_margin_block_start,
        longhands: &["margin-top"],
    },
    Shorthand {
        name: "margin-block-end",
        expand: layout::expand_margin_block_end,
        longhands: &["margin-bottom"],
    },
    Shorthand {
        name: "padding",
        expand: layout::expand_padding,
        longhands: &["padding-top", "padding-right", "padding-bottom", "padding-left"],
    },
    Shorthand {
        name: "padding-inline",
        expand: layout::expand_padding_inline,
        longhands: &["padding-left", "padding-right"],
    },
    Shorthand {
        name: "padding-inline-start",
        expand: layout::expand_padding_inline_start,
        longhands: &["padding-left"],
    },
    Shorthand {
        name: "padding-inline-end",
        expand: layout::expand_padding_inline_end,
        longhands: &["padding-right"],
    },
    Shorthand {
        name: "padding-block",
        expand: layout::expand_padding_block,
        longhands: &["padding-top", "padding-bottom"],
    },
    Shorthand {
        name: "padding-block-start",
        expand: layout::expand_padding_block_start,
        longhands: &["padding-top"],
    },
    Shorthand {
        name: "padding-block-end",
        expand: layout::expand_padding_block_end,
        longhands: &["padding-bottom"],
    },
    Shorthand {
        name: "scroll-padding",
        expand: layout::expand_scroll_padding,
        longhands: &[
            "scroll-padding-top",
            "scroll-padding-right",
            "scroll-padding-bottom",
            "scroll-padding-left",
        ],
    },
    Shorthand {
        name: "scroll-margin",
        expand: layout::expand_scroll_margin,
        longhands: &[
            "scroll-margin-top",
            "scroll-margin-right",
            "scroll-margin-bottom",
            "scroll-margin-left",
        ],
    },
    Shorthand {
        name: "inset",
        expand: layout::expand_inset,
        longhands: &["top", "right", "bottom", "left"],
    },
    Shorthand {
        name: "inset-block",
        expand: layout::expand_inset_block,
        longhands: &["top", "bottom"],
    },
    Shorthand {
        name: "inset-block-start",
        expand: layout::expand_inset_block_start,
        longhands: &["top"],
    },
    Shorthand {
        name: "inset-block-end",
        expand: layout::expand_inset_block_end,
        longhands: &["bottom"],
    },
    Shorthand {
        name: "inset-inline",
        expand: layout::expand_inset_inline,
        longhands: &["left", "right"],
    },
    Shorthand {
        name: "inset-inline-start",
        expand: layout::expand_inset_inline_start,
        longhands: &["left"],
    },
    Shorthand {
        name: "inset-inline-end",
        expand: layout::expand_inset_inline_end,
        longhands: &["right"],
    },
    Shorthand {
        name: "border",
        expand: border::expand_border,
        longhands: &[
            "border-top-width",
            "border-right-width",
            "border-bottom-width",
            "border-left-width",
            "border-top-style",
            "border-right-style",
            "border-bottom-style",
            "border-left-style",
            "border-top-color",
            "border-right-color",
            "border-bottom-color",
            "border-left-color",
        ],
    },
    Shorthand {
        name: "border-top",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderTopWidth,
                CssProperty::BorderTopStyle,
                CssProperty::BorderTopColor,
            )
        },
        longhands: &["border-top-width", "border-top-style", "border-top-color"],
    },
    Shorthand {
        name: "border-right",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderRightWidth,
                CssProperty::BorderRightStyle,
                CssProperty::BorderRightColor,
            )
        },
        longhands: &["border-right-width", "border-right-style", "border-right-color"],
    },
    Shorthand {
        name: "border-bottom",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderBottomWidth,
                CssProperty::BorderBottomStyle,
                CssProperty::BorderBottomColor,
            )
        },
        longhands: &["border-bottom-width", "border-bottom-style", "border-bottom-color"],
    },
    Shorthand {
        name: "border-left",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderLeftWidth,
                CssProperty::BorderLeftStyle,
                CssProperty::BorderLeftColor,
            )
        },
        longhands: &["border-left-width", "border-left-style", "border-left-color"],
    },
    Shorthand {
        name: "border-inline",
        expand: |i| {
            border::expand_border_axis(
                i,
                CssProperty::BorderLeftWidth,
                CssProperty::BorderRightWidth,
                CssProperty::BorderLeftStyle,
                CssProperty::BorderRightStyle,
                CssProperty::BorderLeftColor,
                CssProperty::BorderRightColor,
            )
        },
        longhands: &[
            "border-left-width",
            "border-right-width",
            "border-left-style",
            "border-right-style",
            "border-left-color",
            "border-right-color",
        ],
    },
    Shorthand {
        name: "border-inline-start",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderLeftWidth,
                CssProperty::BorderLeftStyle,
                CssProperty::BorderLeftColor,
            )
        },
        longhands: &["border-left-width", "border-left-style", "border-left-color"],
    },
    Shorthand {
        name: "border-inline-end",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderRightWidth,
                CssProperty::BorderRightStyle,
                CssProperty::BorderRightColor,
            )
        },
        longhands: &["border-right-width", "border-right-style", "border-right-color"],
    },
    Shorthand {
        name: "border-inline-width",
        expand: |i| border::expand_border_axis_width(i, CssProperty::BorderLeftWidth, CssProperty::BorderRightWidth),
        longhands: &["border-left-width", "border-right-width"],
    },
    Shorthand {
        name: "border-inline-style",
        expand: |i| border::expand_border_axis_style(i, CssProperty::BorderLeftStyle, CssProperty::BorderRightStyle),
        longhands: &["border-left-style", "border-right-style"],
    },
    Shorthand {
        name: "border-inline-color",
        expand: |i| border::expand_border_axis_color(i, CssProperty::BorderLeftColor, CssProperty::BorderRightColor),
        longhands: &["border-left-color", "border-right-color"],
    },
    Shorthand {
        name: "border-inline-start-width",
        expand: |i| Ok(vec![CssProperty::BorderLeftWidth(parse_line_width(i)?)]),
        longhands: &["border-left-width"],
    },
    Shorthand {
        name: "border-inline-start-style",
        expand: |i| Ok(vec![CssProperty::BorderLeftStyle(parse_border_style(i)?)]),
        longhands: &["border-left-style"],
    },
    Shorthand {
        name: "border-inline-start-color",
        expand: |i| Ok(vec![CssProperty::BorderLeftColor(parse_color_or_current(i)?)]),
        longhands: &["border-left-color"],
    },
    Shorthand {
        name: "border-inline-end-width",
        expand: |i| Ok(vec![CssProperty::BorderRightWidth(parse_line_width(i)?)]),
        longhands: &["border-right-width"],
    },
    Shorthand {
        name: "border-inline-end-style",
        expand: |i| Ok(vec![CssProperty::BorderRightStyle(parse_border_style(i)?)]),
        longhands: &["border-right-style"],
    },
    Shorthand {
        name: "border-inline-end-color",
        expand: |i| Ok(vec![CssProperty::BorderRightColor(parse_color_or_current(i)?)]),
        longhands: &["border-right-color"],
    },
    Shorthand {
        name: "border-block",
        expand: |i| {
            border::expand_border_axis(
                i,
                CssProperty::BorderTopWidth,
                CssProperty::BorderBottomWidth,
                CssProperty::BorderTopStyle,
                CssProperty::BorderBottomStyle,
                CssProperty::BorderTopColor,
                CssProperty::BorderBottomColor,
            )
        },
        longhands: &[
            "border-top-width",
            "border-bottom-width",
            "border-top-style",
            "border-bottom-style",
            "border-top-color",
            "border-bottom-color",
        ],
    },
    Shorthand {
        name: "border-block-start",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderTopWidth,
                CssProperty::BorderTopStyle,
                CssProperty::BorderTopColor,
            )
        },
        longhands: &["border-top-width", "border-top-style", "border-top-color"],
    },
    Shorthand {
        name: "border-block-end",
        expand: |i| {
            border::expand_border_side(
                i,
                CssProperty::BorderBottomWidth,
                CssProperty::BorderBottomStyle,
                CssProperty::BorderBottomColor,
            )
        },
        longhands: &["border-bottom-width", "border-bottom-style", "border-bottom-color"],
    },
    Shorthand {
        name: "border-block-width",
        expand: |i| border::expand_border_axis_width(i, CssProperty::BorderTopWidth, CssProperty::BorderBottomWidth),
        longhands: &["border-top-width", "border-bottom-width"],
    },
    Shorthand {
        name: "border-block-style",
        expand: |i| border::expand_border_axis_style(i, CssProperty::BorderTopStyle, CssProperty::BorderBottomStyle),
        longhands: &["border-top-style", "border-bottom-style"],
    },
    Shorthand {
        name: "border-block-color",
        expand: |i| border::expand_border_axis_color(i, CssProperty::BorderTopColor, CssProperty::BorderBottomColor),
        longhands: &["border-top-color", "border-bottom-color"],
    },
    Shorthand {
        name: "border-block-start-width",
        expand: |i| Ok(vec![CssProperty::BorderTopWidth(parse_line_width(i)?)]),
        longhands: &["border-top-width"],
    },
    Shorthand {
        name: "border-block-start-style",
        expand: |i| Ok(vec![CssProperty::BorderTopStyle(parse_border_style(i)?)]),
        longhands: &["border-top-style"],
    },
    Shorthand {
        name: "border-block-start-color",
        expand: |i| Ok(vec![CssProperty::BorderTopColor(parse_color_or_current(i)?)]),
        longhands: &["border-top-color"],
    },
    Shorthand {
        name: "border-block-end-width",
        expand: |i| Ok(vec![CssProperty::BorderBottomWidth(parse_line_width(i)?)]),
        longhands: &["border-bottom-width"],
    },
    Shorthand {
        name: "border-block-end-style",
        expand: |i| Ok(vec![CssProperty::BorderBottomStyle(parse_border_style(i)?)]),
        longhands: &["border-bottom-style"],
    },
    Shorthand {
        name: "border-block-end-color",
        expand: |i| Ok(vec![CssProperty::BorderBottomColor(parse_color_or_current(i)?)]),
        longhands: &["border-bottom-color"],
    },
    Shorthand {
        name: "border-width",
        expand: border::expand_border_width,
        longhands: &[
            "border-top-width",
            "border-right-width",
            "border-bottom-width",
            "border-left-width",
        ],
    },
    Shorthand {
        name: "border-style",
        expand: border::expand_border_style,
        longhands: &[
            "border-top-style",
            "border-right-style",
            "border-bottom-style",
            "border-left-style",
        ],
    },
    Shorthand {
        name: "border-color",
        expand: border::expand_border_color,
        longhands: &[
            "border-top-color",
            "border-right-color",
            "border-bottom-color",
            "border-left-color",
        ],
    },
    Shorthand {
        name: "border-radius",
        expand: border::expand_border_radius,
        longhands: &[
            "border-top-left-radius",
            "border-top-right-radius",
            "border-bottom-right-radius",
            "border-bottom-left-radius",
        ],
    },
    Shorthand {
        name: "border-image",
        expand: border::expand_border_image,
        longhands: &[
            "border-image-source",
            "border-image-slice",
            "border-image-width",
            "border-image-repeat",
        ],
    },
    Shorthand {
        name: "background",
        expand: paint::expand_background,
        longhands: &[
            "background-color",
            "background-image",
            "background-size",
            "background-position",
            "background-repeat",
            "background-origin",
            "background-clip",
        ],
    },
    Shorthand {
        name: "mask",
        expand: paint::expand_mask,
        longhands: &[
            "mask-image",
            "mask-mode",
            "mask-origin",
            "mask-clip",
            "mask-size",
            "mask-position",
            "mask-repeat",
        ],
    },
    Shorthand {
        name: "font",
        expand: font::expand_font,
        longhands: &["font-style", "font-weight", "font-size", "line-height", "font-family"],
    },
    Shorthand {
        name: "list-style",
        expand: font::expand_list_style,
        longhands: &["list-style-type", "list-style-position"],
    },
    Shorthand {
        name: "transition",
        expand: paint::expand_transition,
        longhands: &[
            "transition-property",
            "transition-duration",
            "transition-timing-function",
            "transition-delay",
        ],
    },
    Shorthand {
        name: "animation",
        expand: paint::expand_animation,
        longhands: &[
            "animation-name",
            "animation-duration",
            "animation-timing-function",
            "animation-delay",
            "animation-iteration-count",
            "animation-direction",
            "animation-fill-mode",
            "animation-play-state",
        ],
    },
    Shorthand {
        name: "text-decoration",
        expand: paint::expand_text_decoration,
        longhands: &[
            "text-decoration-line",
            "text-decoration-color",
            "text-decoration-thickness",
            "text-decoration-style",
        ],
    },
    Shorthand {
        name: "outline",
        expand: border::expand_outline,
        longhands: &["outline-width", "outline-color", "outline-style"],
    },
    Shorthand {
        name: "-webkit-text-stroke",
        expand: super::text_paint::expand_text_stroke,
        longhands: &["-webkit-text-stroke-width", "-webkit-text-stroke-color"],
    },
];

/// The expansion for `name`, when `name` is a shorthand.
pub(crate) fn shorthand_expander(name: &str) -> Option<ShorthandExpander> {
    SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name.eq_ignore_ascii_case(name))
        .map(|shorthand| shorthand.expand)
}

/// The canonical lowercase CSS name for `name`, when `name` is a shorthand.
pub(crate) fn shorthand_canonical_name(name: &str) -> Option<&'static str> {
    SHORTHANDS
        .iter()
        .find(|shorthand| shorthand.name.eq_ignore_ascii_case(name))
        .map(|shorthand| shorthand.name)
}

fn expand_all<'i>(input: &mut Parser<'i>) -> Result<Vec<CssProperty>, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if ident.eq_ignore_ascii_case("initial") {
        return Ok(crate::property::registry::longhands()
            .iter()
            .filter(|descriptor| !matches!(descriptor.name(), "direction" | "unicode-bidi"))
            .map(|descriptor| descriptor.initial_property())
            .collect());
    }
    Err(())
}

/// Expand 1-4 values to (top, right, bottom, left) per CSS shorthand rules.
pub(crate) fn expand_four<T: Copy>(values: Vec<T>) -> Result<(T, T, T, T), ()> {
    match values.len() {
        1 => Ok((values[0], values[0], values[0], values[0])),
        2 => Ok((values[0], values[1], values[0], values[1])),
        3 => Ok((values[0], values[1], values[2], values[1])),
        4 => Ok((values[0], values[1], values[2], values[3])),
        _ => Err(()),
    }
}

pub(crate) fn sides_from_four<T>((t, r, b, l): (T, T, T, T)) -> Sides<T> {
    Sides {
        top: t,
        right: r,
        bottom: b,
        left: l,
    }
}

/// One to four values `item` reads, for a shorthand that sets four sides.
pub(crate) fn parse_shorthand_lpa<'i>(
    input: &mut Parser<'i>,
    item: impl Fn(&mut Parser<'i>) -> Result<LengthPercentageAuto, ()>,
) -> Result<Vec<LengthPercentageAuto>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(&item) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() { Err(()) } else { Ok(values) }
}

pub(crate) fn parse_shorthand_lp<'i>(input: &mut Parser<'i>) -> Result<Vec<LengthPercentage>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() { Err(()) } else { Ok(values) }
}
