//! Sizing rows: identifiers 60-79.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_sizing {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        60, "width", Width -> width,
            grammar grammar!(parse_sizing_length => CssProperty::Width,
                values ["auto", "min-content", "max-content", "fit-content", "stretch"]),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        61, "height", Height -> height,
            grammar grammar!(parse_sizing_length => CssProperty::Height,
                values ["auto", "min-content", "max-content", "fit-content", "stretch"]),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        62, "min-width", MinWidth -> min_width,
            grammar grammar!(
                parse_sizing_length => CssProperty::MinWidth,
                values ["auto", "min-content", "max-content", "fit-content", "stretch"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        63, "min-height", MinHeight -> min_height,
            grammar grammar!(
                parse_sizing_length => CssProperty::MinHeight,
                values ["auto", "min-content", "max-content", "fit-content", "stretch"]
            ),
            initial "auto",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        64, "max-width", MaxWidth -> max_width,
            grammar grammar!(
                parse_max_sizing_length => CssProperty::MaxWidth,
                values ["none", "min-content", "max-content", "fit-content", "stretch"]
            ),
            initial "none",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        65, "max-height", MaxHeight -> max_height,
            grammar grammar!(
                parse_max_sizing_length => CssProperty::MaxHeight,
                values ["none", "min-content", "max-content", "fit-content", "stretch"]
            ),
            initial "none",
            animate Length,
            kinds [Keyword, LengthPercentage], editor control::LENGTH, damage LAYOUT;

        // Decides what the six sizing longhands above measure, so it damages
        // layout for the whole subtree the same way a size change does.
        66, "box-sizing", BoxSizing -> box_sizing,
            grammar keywords!(CssProperty::BoxSizing {
                "content-box" => BoxSizing::ContentBox,
                "border-box" => BoxSizing::BorderBox,
            }),
            initial "content-box",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT;

        // `auto` is stored as no ratio rather than as a sentinel number, so the
        // layout mapping hands taffy the same `Option` the cascade produced. The
        // editor gets text because no number control spells both `auto` and the
        // two-number `16 / 9` form, and zero is not a ratio a spinner could floor.
        67, "aspect-ratio", AspectRatio -> aspect_ratio,
            grammar grammar!(parse_aspect_ratio => CssProperty::AspectRatio, values ["auto"]),
            initial "auto",
            animate Number with (
                |style| style.aspect_ratio.map(::acacia_value::Value::from_f32),
                |style, value| {
                    if let ::acacia_value::Value::Float(v) = value {
                        style.aspect_ratio = Some((*v as f32).max(f32::MIN_POSITIVE));
                    }
                }
            ),
            kinds [Keyword, Number], editor control::TEXT, damage LAYOUT;

        }
    };
}
