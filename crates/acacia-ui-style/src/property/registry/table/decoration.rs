//! Box decoration and accent rows: identifiers 530-549.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_decoration {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        530, "box-decoration-break", BoxDecorationBreak -> box_decoration_break,
            grammar keywords!(CssProperty::BoxDecorationBreak {
                "slice" => BoxDecorationBreak::Slice,
                "clone" => BoxDecorationBreak::Clone,
            }),
            initial "slice",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        531, "accent-color", AccentColor -> accent_color,
            grammar grammar!(parse_auto_color => CssProperty::AccentColor, values ["auto"]),
            initial "auto",
            inherit yes,
            animate Color,
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        }
    };
}
