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
        name: "margin",
        expand: layout::expand_margin,
        longhands: &["margin-top", "margin-right", "margin-bottom", "margin-left"],
    },
    Shorthand {
        name: "padding",
        expand: layout::expand_padding,
        longhands: &["padding-top", "padding-right", "padding-bottom", "padding-left"],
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
