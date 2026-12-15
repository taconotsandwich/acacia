//! Layer effect and blending rows: identifiers 320-339.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_layer_effects {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A blend changes how a drawn subtree lands on what is beneath it and
        // nothing about where anything is, so it damages paint alone, as a
        // filter does.
        320, "mix-blend-mode", MixBlendMode -> mix_blend_mode,
            grammar keywords!(CssProperty::MixBlendMode {
                "normal" => UIBlendMode::Normal,
                "multiply" => UIBlendMode::Multiply,
                "screen" => UIBlendMode::Screen,
                "overlay" => UIBlendMode::Overlay,
                "darken" => UIBlendMode::Darken,
                "lighten" => UIBlendMode::Lighten,
                "color-dodge" => UIBlendMode::ColorDodge,
                "color-burn" => UIBlendMode::ColorBurn,
                "hard-light" => UIBlendMode::HardLight,
                "soft-light" => UIBlendMode::SoftLight,
                "difference" => UIBlendMode::Difference,
                "exclusion" => UIBlendMode::Exclusion,
                "hue" => UIBlendMode::Hue,
                "saturation" => UIBlendMode::Saturation,
                "color" => UIBlendMode::Color,
                "luminosity" => UIBlendMode::Luminosity,
                "plus-lighter" => UIBlendMode::PlusLighter,
            }),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        // A custom material paints the element's surface using a user material shader/instance
        // without changing box layout.
        321, "-acacia-material", Material -> material,
            grammar grammar!(parse_material_source => CssProperty::Material, values ["none"]),
            initial "none",
            kinds [Keyword, AssetId, String], editor control::TEXT, damage PAINT;

        322, "isolation", Isolation -> isolation,
            grammar keywords!(CssProperty::Isolation {
                "auto" => Isolation::Auto,
                "isolate" => Isolation::Isolate,
            }),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
