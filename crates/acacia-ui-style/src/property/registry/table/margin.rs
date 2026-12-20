//! Margin rows: identifiers 90-99.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_margin {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        90, "margin-top", MarginTop -> margin.top,
            grammar grammar!(
                parse_margin => CssProperty::MarginTop,
                values ["auto"]
            ),
            initial "0px",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        91, "margin-right", MarginRight -> margin.right,
            grammar grammar!(
                parse_margin => CssProperty::MarginRight,
                values ["auto"]
            ),
            initial "0px",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        92, "margin-bottom", MarginBottom -> margin.bottom,
            grammar grammar!(
                parse_margin => CssProperty::MarginBottom,
                values ["auto"]
            ),
            initial "0px",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        93, "margin-left", MarginLeft -> margin.left,
            grammar grammar!(
                parse_margin => CssProperty::MarginLeft,
                values ["auto"]
            ),
            initial "0px",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        }
    };
}
