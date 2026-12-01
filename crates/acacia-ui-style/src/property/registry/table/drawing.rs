//! Paint source and drawing rows: identifiers 340-359.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_drawing {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // What paints the inside of a drawn path. A path is a stroke until it
        // is given a fill, so the initial fill is one that paints nothing.
        // Both rows inherit, as their SVG namesakes do, so a group of paths
        // takes one fill from the box that holds them.
        340, "fill", Fill -> fill,
            grammar grammar!(parse_color => CssProperty::Fill),
            initial "transparent",
            inherit yes,
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        341, "fill-rule", FillRule -> fill_rule,
            grammar keywords!(CssProperty::FillRule {
                "nonzero" => UiFillRule::NonZero,
                "evenodd" => UiFillRule::EvenOdd,
            }),
            initial "nonzero",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
