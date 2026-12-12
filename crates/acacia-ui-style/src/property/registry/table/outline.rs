//! Outline rows: identifiers 240-249.
//!
//! The `outline` shorthand has no identifier of its own, the way `transition`
//! has none: it is expanded into these longhands before the cascade sees it.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_outline {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // An outline is drawn outside the border box and is not part of it, so
        // none of these four moves anything: they are ink alone. That is the
        // whole difference between an outline and a border, and it is why a
        // focus ring can appear without reflowing the page under it.
        240, "outline-width", OutlineWidth -> outline_width,
            grammar grammar!(parse_outline_width => CssProperty::OutlineWidth,
                values ["thin", "medium", "thick"]),
            initial "medium",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        241, "outline-color", OutlineColor -> outline_color,
            grammar grammar!(parse_color_or_current => CssProperty::OutlineColor,
                values ["currentcolor"]),
            initial "currentcolor",
            animate Color with (
                |style| $crate::animation::color_or_current_read(style.outline_color, style.color),
                |style, value| {
                    $crate::animation::color_or_current_write(&mut style.outline_color, style.color, value);
                }
            ),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        242, "outline-style", OutlineStyle -> outline_style,
            grammar grammar!(parse_outline_style => CssProperty::OutlineStyle,
                values ["none", "solid", "dotted", "dashed"]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        243, "outline-offset", OutlineOffset -> outline_offset,
            grammar pixels!(parse_outline_offset => CssProperty::OutlineOffset, at least f32::MIN),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        }
    };
}
