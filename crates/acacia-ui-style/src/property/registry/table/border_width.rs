//! Border width rows: identifiers 110-119.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_width {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        110, "border-top-width", BorderTopWidth -> border_width.top,
            grammar grammar!(parse_line_width => CssProperty::BorderTopWidth,
                values ["thin", "medium", "thick"]),
            initial "medium",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

        111, "border-right-width", BorderRightWidth -> border_width.right,
            grammar grammar!(parse_line_width => CssProperty::BorderRightWidth,
                values ["thin", "medium", "thick"]),
            initial "medium",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

        112, "border-bottom-width", BorderBottomWidth -> border_width.bottom,
            grammar grammar!(parse_line_width => CssProperty::BorderBottomWidth,
                values ["thin", "medium", "thick"]),
            initial "medium",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

        113, "border-left-width", BorderLeftWidth -> border_width.left,
            grammar grammar!(parse_line_width => CssProperty::BorderLeftWidth,
                values ["thin", "medium", "thick"]),
            initial "medium",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

        }
    };
}
