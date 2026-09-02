//! Border color rows: identifiers 120-129.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_color {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        120, "border-top-color", BorderTopColor -> border_color.top,
            grammar grammar!(parse_color => CssProperty::BorderTopColor),
            initial "black",
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        121, "border-right-color", BorderRightColor -> border_color.right,
            grammar grammar!(parse_color => CssProperty::BorderRightColor),
            initial "black",
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        122, "border-bottom-color", BorderBottomColor -> border_color.bottom,
            grammar grammar!(parse_color => CssProperty::BorderBottomColor),
            initial "black",
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        123, "border-left-color", BorderLeftColor -> border_color.left,
            grammar grammar!(parse_color => CssProperty::BorderLeftColor),
            initial "black",
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        }
    };
}
