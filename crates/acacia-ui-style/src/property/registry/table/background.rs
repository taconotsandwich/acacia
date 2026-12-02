//! Background rows: identifiers 150-169.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_background {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        150, "background-color", BackgroundColor -> background_color,
            grammar grammar!(parse_color => CssProperty::BackgroundColor),
            initial "transparent",
            animate Color,
            kinds [Color], editor control::COLOR, damage PAINT;

        151, "background-image", BackgroundImage -> background_image,
            grammar grammar!(parse_background_image => CssProperty::BackgroundImage),
            initial "none",
            kinds [String, Gradient], editor control::TEXT, damage PAINT;

        // Two axes of `auto | <length-percentage> | cover | contain` have no
        // canonical payload yet.
        152, "background-size", BackgroundSize -> background_size,
            grammar grammar!(parse_background_size => CssProperty::BackgroundSize),
            initial "auto",
            kinds [], editor control::TEXT, damage PAINT;

        153, "background-position", BackgroundPosition -> background_position,
            grammar grammar!(parse_background_position => CssProperty::BackgroundPosition),
            initial "0% 0%",
            animate Vector,
            kinds [Position2], editor control::TEXT, damage PAINT;

        // Two axes of repeat keywords have no canonical payload yet.
        154, "background-repeat", BackgroundRepeat -> background_repeat,
            grammar grammar!(parse_background_repeat => CssProperty::BackgroundRepeat),
            initial "repeat",
            kinds [], editor control::TEXT, damage PAINT;

        // Clipping is geometry, not a scissor: the colour rect and the image
        // quad are both emitted at the named box, so the rounded corners the
        // border already follows clip the background too.
        155, "background-clip", BackgroundClip -> background_clip,
            grammar keywords!(CssProperty::BackgroundClip {
                "border-box" => BackgroundBox::BorderBox,
                "padding-box" => BackgroundBox::PaddingBox,
                "content-box" => BackgroundBox::ContentBox,
            }),
            initial "border-box",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        156, "background-origin", BackgroundOrigin -> background_origin,
            grammar keywords!(CssProperty::BackgroundOrigin {
                "border-box" => BackgroundBox::BorderBox,
                "padding-box" => BackgroundBox::PaddingBox,
                "content-box" => BackgroundBox::ContentBox,
            }),
            initial "padding-box",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
