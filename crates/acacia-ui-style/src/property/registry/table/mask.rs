//! Mask rows: identifiers 260-269.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_mask {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A mask scales what the subtree already drew, so it damages paint
        // alone: the boxes keep the room and the positions they were given and
        // only how much of them arrives changes, exactly as with `clip-path`.
        // The source is spelled as a background image is and parsed by that
        // very grammar, gradients included, so one key names one image
        // whichever longhand asks for it and the resolver behind them never
        // learns there are two.
        260, "mask-image", MaskImage -> mask_image,
            grammar grammar!(parse_background_image => CssProperty::MaskImage),
            initial "none",
            kinds [String, Gradient], editor control::TEXT, damage PAINT;

        261, "mask-mode", MaskMode -> mask_mode,
            grammar keywords!(CssProperty::MaskMode {
                "match-source" => MaskMode::MatchSource,
                "alpha" => MaskMode::Alpha,
                "luminance" => MaskMode::Luminance,
            }),
            initial "match-source",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        262, "mask-origin", MaskOrigin -> mask_origin,
            grammar keywords!(CssProperty::MaskOrigin {
                "border-box" => BackgroundBox::BorderBox,
                "padding-box" => BackgroundBox::PaddingBox,
                "content-box" => BackgroundBox::ContentBox,
            }),
            initial "border-box",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        263, "mask-clip", MaskClip -> mask_clip,
            grammar keywords!(CssProperty::MaskClip {
                "border-box" => MaskClip::BorderBox,
                "padding-box" => MaskClip::PaddingBox,
                "content-box" => MaskClip::ContentBox,
                "no-clip" => MaskClip::NoClip,
            }),
            initial "border-box",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        264, "mask-size", MaskSize -> mask_size,
            grammar grammar!(parse_background_size => CssProperty::MaskSize),
            initial "auto",
            kinds [], editor control::TEXT, damage PAINT;

        265, "mask-position", MaskPosition -> mask_position,
            grammar grammar!(parse_standalone_position => CssProperty::MaskPosition),
            initial "0% 0%",
            animate Vector,
            kinds [Position2], editor control::TEXT, damage PAINT;

        266, "mask-repeat", MaskRepeat -> mask_repeat,
            grammar grammar!(parse_background_repeat => CssProperty::MaskRepeat),
            initial "repeat",
            kinds [], editor control::TEXT, damage PAINT;

        }
    };
}
