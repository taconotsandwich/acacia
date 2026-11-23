//! Text paint and fitting rows: identifiers 360-379.
//!
//! The `text-stroke` shorthand has no identifier of its own, the way `outline`
//! has none: it is expanded into its longhands before the cascade sees it.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_text_paint {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A stroke is drawn along each glyph's outline, over its fill, from
        // the shape the text already has: a wider stroke rasterizes new
        // bitmaps but moves no glyph, so neither longhand costs a layout. Both
        // inherit, so one rule outlines every run of text under it.
        360, "text-stroke-width", TextStrokeWidth -> text_stroke_width,
            grammar pixels!(parse_text_stroke_width => CssProperty::TextStrokeWidth,
                at least 0.0),
            initial "0px",
            inherit yes,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        361, "text-stroke-color", TextStrokeColor -> text_stroke_color,
            grammar grammar!(parse_color_or_current => CssProperty::TextStrokeColor,
                values ["currentcolor"]),
            initial "currentcolor",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        }
    };
}
