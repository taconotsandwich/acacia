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
                "normal" => BlendMode::Normal,
                "multiply" => BlendMode::Multiply,
                "screen" => BlendMode::Screen,
                "overlay" => BlendMode::Overlay,
                "darken" => BlendMode::Darken,
                "lighten" => BlendMode::Lighten,
                "color-dodge" => BlendMode::ColorDodge,
                "color-burn" => BlendMode::ColorBurn,
                "hard-light" => BlendMode::HardLight,
                "soft-light" => BlendMode::SoftLight,
                "difference" => BlendMode::Difference,
                "exclusion" => BlendMode::Exclusion,
                "hue" => BlendMode::Hue,
                "saturation" => BlendMode::Saturation,
                "color" => BlendMode::Color,
                "luminosity" => BlendMode::Luminosity,
                "plus-lighter" => BlendMode::PlusLighter,
            }),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
