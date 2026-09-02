//! Box and stacking rows: identifiers 1-19.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_box_and_stacking {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        1, "display", Display -> display,
            grammar keywords!(CssProperty::Display {
                "block" => Display::Block,
                "flex" => Display::Flex,
                "grid" => Display::Grid,
                "none" => Display::None,
            }),
            initial "block",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        2, "position", Position -> position,
            grammar keywords!(CssProperty::Position {
                "static" => Position::Static,
                "relative" => Position::Relative,
                "absolute" => Position::Absolute,
            }),
            initial "static",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        3, "overflow", Overflow -> overflow,
            grammar keywords!(CssProperty::Overflow {
                "visible" => Overflow::Visible,
                "hidden" => Overflow::Hidden,
                "scroll" => Overflow::Scroll,
            }),
            initial "visible",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        // Inherited: a hidden element still occupies layout space and paints
        // nothing, while a visible descendant of a hidden ancestor reveals itself.
        4, "visibility", Visibility -> visibility,
            grammar keywords!(CssProperty::Visibility {
                "visible" => Visibility::Visible,
                "hidden" => Visibility::Hidden,
            }),
            initial "visible",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        // Hit testing reads this live, so a change rebuilds nothing.
        5, "pointer-events", PointerEvents -> pointer_events,
            grammar keywords!(CssProperty::PointerEvents {
                "auto" => PointerEvents::Auto,
                "none" => PointerEvents::None,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        // The pointer reads this live, so a change rebuilds nothing.
        6, "cursor", Cursor -> cursor,
            grammar keywords!(CssProperty::Cursor {
                "default" => Cursor::Default,
                "pointer" => Cursor::Pointer,
                "text" => Cursor::Text,
                "grab" => Cursor::Grab,
                "grabbing" => Cursor::Grabbing,
                "not-allowed" => Cursor::NotAllowed,
                "none" => Cursor::CursorNone,
            }),
            initial "default",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        7, "z-index", ZIndex -> z_index,
            grammar grammar!(parse_z_index => CssProperty::ZIndex),
            initial "auto",
            kinds [Keyword, Integer], editor control::INTEGER, damage PAINT;

        }
    };
}
