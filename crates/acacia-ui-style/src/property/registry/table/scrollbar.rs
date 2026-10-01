//! Scrollbar rows: identifiers 280-289.
//!
//! How a box that scrolls draws its bars. A bar is no node, so nothing styles
//! it but its owner: these are read on the box that scrolls, where its bars
//! are painted and pointed at, and nowhere else. Every one starts as `auto`,
//! which is the engine's own bar, and inherits, as `scrollbar-visibility`
//! does, so one rule at the top of a screen styles every list under it. A bar
//! is drawn over the box's own edge, so none of them lays anything out again.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_scrollbar {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // How deep the strip along the box's far edge is; `auto` is 12px.
        280, "scrollbar-size", ScrollbarSize -> scrollbar.size,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarSize,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How deep the thumb is at rest; `auto` fills the strip inside the
        // thumb's inset.
        281, "scrollbar-thumb-size", ScrollbarThumbSize -> scrollbar.thumb_size,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarThumbSize,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How deep the thumb is while the bar is hovered or its thumb held;
        // `auto` keeps the size it has at rest.
        282, "scrollbar-hover-thumb-size", ScrollbarHoverThumbSize -> scrollbar.hover_thumb_size,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarHoverThumbSize,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // The shortest the thumb is drawn, so a long page still leaves
        // something to take hold of; `auto` is 24px.
        283, "scrollbar-thumb-min-length", ScrollbarThumbMinLength -> scrollbar.thumb_min_length,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarThumbMinLength,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How far short of either end of the strip the thumb's travel stops;
        // `auto` is none.
        284, "scrollbar-track-inset", ScrollbarTrackInset -> scrollbar.track_inset,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarTrackInset,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How far in from the box's edge the thumb sits; `auto` is none.
        285, "scrollbar-thumb-inset", ScrollbarThumbInset -> scrollbar.thumb_inset,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarThumbInset,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // How round the strip and the thumb are, each held to half its own
        // depth; `auto` is square.
        286, "scrollbar-radius", ScrollbarRadius -> scrollbar.radius,
            grammar grammar!(parse_scrollbar_length => CssProperty::ScrollbarRadius,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        // `auto` is a dark thumb that reads on any light surface.
        287, "scrollbar-thumb-color", ScrollbarThumbColor -> scrollbar.thumb_color,
            grammar grammar!(parse_scrollbar_color => CssProperty::ScrollbarThumbColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // The strip at rest; `auto` is a faint shade over the content.
        288, "scrollbar-track-color", ScrollbarTrackColor -> scrollbar.track_color,
            grammar grammar!(parse_scrollbar_color => CssProperty::ScrollbarTrackColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        // The strip while the bar is hovered or its thumb held; `auto` keeps
        // the colour it has at rest.
        289, "scrollbar-hover-track-color", ScrollbarHoverTrackColor -> scrollbar.hover_track_color,
            grammar grammar!(parse_scrollbar_color => CssProperty::ScrollbarHoverTrackColor,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        }
    };
}
