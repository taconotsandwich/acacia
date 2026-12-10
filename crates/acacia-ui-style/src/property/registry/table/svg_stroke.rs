//! SVG stroke shape rows: identifiers 420-423.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_svg_stroke {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // How open endpoints of a stroked SVG path or shape are capped; web initial is `butt`.
        420, "stroke-linecap", StrokeLinecap -> stroke_linecap,
            grammar keywords!(CssProperty::StrokeLinecap {
                "butt" => StrokeLinecap::Butt,
                "round" => StrokeLinecap::Round,
                "square" => StrokeLinecap::Square,
            }),
            initial "butt",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        // How corners of a stroked SVG path or shape are joined; web initial is `miter`.
        421, "stroke-linejoin", StrokeLinejoin -> stroke_linejoin,
            grammar keywords!(CssProperty::StrokeLinejoin {
                "miter" => StrokeLinejoin::Miter,
                "round" => StrokeLinejoin::Round,
                "bevel" => StrokeLinejoin::Bevel,
            }),
            initial "miter",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
