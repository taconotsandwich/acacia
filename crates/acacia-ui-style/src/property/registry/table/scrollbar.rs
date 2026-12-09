//! Scrollbar rows: standard longhands 303-305 (with 280-302 retired in favour
//! of `::-acacia-scrollbar*` pseudo-elements) and part behaviour rows 404-406.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_scrollbar {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        303, "scrollbar-width", ScrollbarWidth -> scrollbar_width,
            grammar keywords!(CssProperty::ScrollbarWidth {
                "auto" => ScrollbarWidth::Auto,
                "thin" => ScrollbarWidth::Thin,
                "none" => ScrollbarWidth::None,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        304, "scrollbar-color", ScrollbarColor -> scrollbar_color,
            grammar grammar!(parse_scrollbar_colors => CssProperty::ScrollbarColor),
            initial "auto",
            inherit yes,
            kinds [], editor control::TEXT, damage PAINT;

        305, "scrollbar-gutter", ScrollbarGutter -> scrollbar_gutter,
            grammar grammar!(parse_scrollbar_gutter => CssProperty::ScrollbarGutter,
                values ["auto", "stable", "stable both-edges"]),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        }
    };
}

macro_rules! rows_scrollbar_parts {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // How far a click on `::-acacia-scrollbar-button` steps the box; `auto` is one line.
        404, "-acacia-scrollbar-step", AcaciaScrollbarStep -> acacia_scrollbar_step,
            grammar grammar!(parse_scrollbar_length => CssProperty::AcaciaScrollbarStep,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage NONE;

        // What a press on `::-acacia-scrollbar-track` beside the thumb does: page toward it,
        // or drag the box at the thumb's rate.
        405, "-acacia-scrollbar-track-press", AcaciaScrollbarTrackPress -> acacia_scrollbar_track_press,
            grammar keywords!(CssProperty::AcaciaScrollbarTrackPress {
                "page" => ScrollbarTrackPress::Page,
                "drag" => ScrollbarTrackPress::Drag,
            }),
            initial "page",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // Tip radius of the rounded triangle glyph painted for `::-acacia-scrollbar-button`.
        406, "-acacia-scrollbar-glyph-radius", AcaciaScrollbarGlyphRadius -> acacia_scrollbar_glyph_radius,
            grammar grammar!(parse_scrollbar_length => CssProperty::AcaciaScrollbarGlyphRadius,
                values ["auto"]),
            initial "auto",
            inherit yes,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage PAINT;

        }
    };
}
