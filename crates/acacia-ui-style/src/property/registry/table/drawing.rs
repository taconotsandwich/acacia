//! Paint source and drawing rows: identifiers 340-359.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_drawing {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // What paints the inside of a drawn path (`black` initially, or `none`
        // for no fill). Both rows inherit, as their SVG namesakes do, so a
        // group of paths can take one fill from the box that holds them.
        340, "fill", Fill -> fill,
            grammar grammar!(parse_svg_paint => CssProperty::Fill,
                values ["none", "currentcolor"]),
            initial "black",
            inherit yes,
            animate Color with (
                |style| $crate::animation::svg_paint_read(style.fill, style.color),
                |style, value| {
                    $crate::animation::svg_paint_write(&mut style.fill, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        341, "fill-rule", FillRule -> fill_rule,
            grammar keywords!(CssProperty::FillRule {
                "nonzero" => UIFillRule::NonZero,
                "evenodd" => UIFillRule::EvenOdd,
            }),
            initial "nonzero",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
