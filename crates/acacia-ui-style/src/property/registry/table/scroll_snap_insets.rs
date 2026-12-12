//! Scroll snap padding and margin rows: identifiers 550-569.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_scroll_snap_insets {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        550, "scroll-padding-top", ScrollPaddingTop -> scroll_padding.top,
            grammar grammar!(
                parse_scroll_padding => CssProperty::ScrollPaddingTop,
                values ["auto"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage NONE;

        551, "scroll-padding-right", ScrollPaddingRight -> scroll_padding.right,
            grammar grammar!(
                parse_scroll_padding => CssProperty::ScrollPaddingRight,
                values ["auto"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage NONE;

        552, "scroll-padding-bottom", ScrollPaddingBottom -> scroll_padding.bottom,
            grammar grammar!(
                parse_scroll_padding => CssProperty::ScrollPaddingBottom,
                values ["auto"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage NONE;

        553, "scroll-padding-left", ScrollPaddingLeft -> scroll_padding.left,
            grammar grammar!(
                parse_scroll_padding => CssProperty::ScrollPaddingLeft,
                values ["auto"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage NONE;

        554, "scroll-margin-top", ScrollMarginTop -> scroll_margin.top,
            grammar pixels!(parse_scroll_margin => CssProperty::ScrollMarginTop, at least f32::MIN),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage NONE;

        555, "scroll-margin-right", ScrollMarginRight -> scroll_margin.right,
            grammar pixels!(parse_scroll_margin => CssProperty::ScrollMarginRight, at least f32::MIN),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage NONE;

        556, "scroll-margin-bottom", ScrollMarginBottom -> scroll_margin.bottom,
            grammar pixels!(parse_scroll_margin => CssProperty::ScrollMarginBottom, at least f32::MIN),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage NONE;

        557, "scroll-margin-left", ScrollMarginLeft -> scroll_margin.left,
            grammar pixels!(parse_scroll_margin => CssProperty::ScrollMarginLeft, at least f32::MIN),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage NONE;

        }
    };
}
