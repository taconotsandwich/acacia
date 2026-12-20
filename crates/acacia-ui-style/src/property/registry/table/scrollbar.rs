//! Standard scrollbar longhands (rows 303-305).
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
