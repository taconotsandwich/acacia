//! Typography and inline layout rows: identifiers 510-529.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_typography {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        510, "vertical-align", VerticalAlign -> vertical_align,
            grammar grammar!(parse_vertical_align => CssProperty::VerticalAlign,
                values ["baseline", "top", "middle", "bottom", "sub", "super", "text-top", "text-bottom"]),
            initial "baseline",
            kinds [Keyword, LengthPercentage], editor control::TEXT, damage LAYOUT | PAINT;

        511, "text-indent", TextIndent -> text_indent,
            grammar grammar!(parse_length_percentage => CssProperty::TextIndent),
            initial "0px",
            inherit yes,
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage LAYOUT | PAINT;

        512, "list-style-type", ListStyleType -> list_style_type,
            grammar keywords!(CssProperty::ListStyleType {
                "disc" => ListStyleType::Disc,
                "circle" => ListStyleType::Circle,
                "square" => ListStyleType::Square,
                "decimal" => ListStyleType::Decimal,
                "none" => ListStyleType::None,
                "disclosure-closed" => ListStyleType::DisclosureClosed,
                "disclosure-open" => ListStyleType::DisclosureOpen,
            }),
            initial "disc",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        513, "list-style-position", ListStylePosition -> list_style_position,
            grammar keywords!(CssProperty::ListStylePosition {
                "outside" => ListStylePosition::Outside,
                "inside" => ListStylePosition::Inside,
            }),
            initial "outside",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        514, "unicode-bidi", UnicodeBidi -> unicode_bidi,
            grammar keywords!(CssProperty::UnicodeBidi {
                "normal" => UnicodeBidi::Normal,
                "embed" => UnicodeBidi::Embed,
                "isolate" => UnicodeBidi::Isolate,
                "bidi-override" => UnicodeBidi::BidiOverride,
                "isolate-override" => UnicodeBidi::IsolateOverride,
                "plaintext" => UnicodeBidi::Plaintext,
            }),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage LAYOUT | PAINT;

        }
    };
}
