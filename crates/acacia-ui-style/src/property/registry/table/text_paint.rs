//! Text paint and fitting rows: identifiers 360-379.
//!
//! The `-webkit-text-stroke` shorthand has no identifier of its own, the way
//! `outline` has none: it is expanded into its longhands before the cascade
//! sees it.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_text_paint {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A stroke is drawn along each glyph's outline, over its fill, from
        // the shape the text already has: a wider stroke rasterizes new
        // bitmaps but moves no glyph, so neither longhand costs a layout. Both
        // inherit, so one rule outlines every run of text under it.
        360, "-webkit-text-stroke-width", TextStrokeWidth -> text_stroke_width,
            grammar pixels!(parse_text_stroke_width => CssProperty::TextStrokeWidth,
                at least 0.0),
            initial "0px",
            inherit yes,
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        361, "-webkit-text-stroke-color", TextStrokeColor -> text_stroke_color,
            grammar grammar!(parse_color_or_current => CssProperty::TextStrokeColor,
                values ["currentcolor"]),
            initial "currentcolor",
            inherit yes,
            animate Color with (
                |style| $crate::animation::color_or_current_read(style.text_stroke_color, style.color),
                |style, value| {
                    $crate::animation::color_or_current_write(&mut style.text_stroke_color, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // A shadow is the glyphs the text already has, moved, blurred and
        // drawn in one colour behind it, so it costs no layout either. It
        // inherits, as CSS's does. A typed write is a shadow list of at most
        // one unspread outset shadow, which is all the grammar spells.
        362, "text-shadow", TextShadow -> text_shadow,
            grammar grammar!(parse_text_shadow => CssProperty::TextShadow),
            initial "none",
            inherit yes,
            animate Shadow with (
                |style| $crate::animation::text_shadow_to_animatable(style.text_shadow, Some(style.color)),
                |style, value| {
                    style.text_shadow = $crate::animation::Animatable::with_animatable(&style.text_shadow, value);
                }
            ),
            kinds [ShadowList], editor control::TEXT, damage PAINT;

        // The size a text is shaped at decides how wide and tall it is, so a
        // fit costs a layout, as `font-size` does. It inherits as `font-size`
        // does, so it reaches the text nodes under the element it is written
        // on. A fit policy has no typed form yet.
        363, "text-fit", TextFit -> text_fit,
            grammar grammar!(parse_text_fit => CssProperty::TextFit),
            initial "none",
            inherit yes,
            kinds [], editor control::TEXT, damage LAYOUT | PAINT;

        364, "text-rendering", TextRendering -> text_rendering,
            grammar keywords!(CssProperty::TextRendering {
                "auto" => TextRendering::Auto,
                "optimizeSpeed" => TextRendering::OptimizeSpeed,
                "optimizeLegibility" => TextRendering::OptimizeLegibility,
                "geometricPrecision" => TextRendering::GeometricPrecision,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        365, "text-underline-offset", TextUnderlineOffset -> text_underline_offset,
            grammar grammar!(parse_length_percentage_auto => CssProperty::TextUnderlineOffset,
                values ["auto"]),
            initial "auto",
            inherit yes,
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::TEXT, damage PAINT;

        366, "text-decoration-skip-ink", TextDecorationSkipInk -> text_decoration_skip_ink,
            grammar keywords!(CssProperty::TextDecorationSkipInk {
                "auto" => TextDecorationSkipInk::Auto,
                "none" => TextDecorationSkipInk::None,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
