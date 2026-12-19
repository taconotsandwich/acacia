//! Inset rows: identifiers 80-89.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_inset {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        80, "top", Top -> inset.top,
            grammar grammar!(parse_inset => CssProperty::Top, values ["auto"]),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        81, "right", Right -> inset.right,
            grammar grammar!(parse_inset => CssProperty::Right, values ["auto"]),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        82, "bottom", Bottom -> inset.bottom,
            grammar grammar!(parse_inset => CssProperty::Bottom, values ["auto"]),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        83, "left", Left -> inset.left,
            grammar grammar!(parse_inset => CssProperty::Left, values ["auto"]),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        }
    };
}
