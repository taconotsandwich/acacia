//! CSS web-name additions in identifiers 410-419.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_web_css {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // The glyph fill colour, separate from `color` so `currentcolor` in
        // stroke, decoration and shadow continues to follow `color`.
        410, "-webkit-text-fill-color", TextFillColor -> text_fill_color,
            grammar grammar!(parse_color_or_current => CssProperty::TextFillColor,
                values ["currentcolor"]),
            initial "currentcolor",
            inherit yes,
            animate Color with (
                |style| $crate::animation::color_or_current_read(style.text_fill_color, style.color),
                |style, value| {
                    $crate::animation::color_or_current_write(&mut style.text_fill_color, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        }
    };
}
