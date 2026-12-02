//! Border style rows: identifiers 500-509.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_style {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        500, "border-top-style", BorderTopStyle -> border_style.top,
            grammar grammar!(parse_border_style => CssProperty::BorderTopStyle,
                values ["none", "hidden", "solid", "dotted", "dashed", "double"]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        501, "border-right-style", BorderRightStyle -> border_style.right,
            grammar grammar!(parse_border_style => CssProperty::BorderRightStyle,
                values ["none", "hidden", "solid", "dotted", "dashed", "double"]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        502, "border-bottom-style", BorderBottomStyle -> border_style.bottom,
            grammar grammar!(parse_border_style => CssProperty::BorderBottomStyle,
                values ["none", "hidden", "solid", "dotted", "dashed", "double"]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        503, "border-left-style", BorderLeftStyle -> border_style.left,
            grammar grammar!(parse_border_style => CssProperty::BorderLeftStyle,
                values ["none", "hidden", "solid", "dotted", "dashed", "double"]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
