//! Padding rows: identifiers 100-109.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_padding {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        100, "padding-top", PaddingTop -> padding.top,
            grammar grammar!(parse_length_percentage => CssProperty::PaddingTop),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

        101, "padding-right", PaddingRight -> padding.right,
            grammar grammar!(parse_length_percentage => CssProperty::PaddingRight),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

        102, "padding-bottom", PaddingBottom -> padding.bottom,
            grammar grammar!(parse_length_percentage => CssProperty::PaddingBottom),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

        103, "padding-left", PaddingLeft -> padding.left,
            grammar grammar!(parse_length_percentage => CssProperty::PaddingLeft),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT;

        }
    };
}
