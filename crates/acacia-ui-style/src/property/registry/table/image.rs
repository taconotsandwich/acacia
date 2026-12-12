//! Image presentation rows: identifiers 210-229.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_image {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // These say how a replaced element's own image is sized in its box, so
        // they sit apart from the background rows: an element can carry a
        // background image and replaced content at once, and the two are fitted
        // by different declarations even though one resolver settles both.
        210, "object-fit", ObjectFit -> object_fit,
            grammar keywords!(CssProperty::ObjectFit {
                "fill" => UiObjectFit::Fill,
                "contain" => UiObjectFit::Contain,
                "cover" => UiObjectFit::Cover,
                "none" => UiObjectFit::None,
                "scale-down" => UiObjectFit::ScaleDown,
            }),
            initial "fill",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        211, "object-position", ObjectPosition -> object_position,
            grammar grammar!(parse_standalone_position => CssProperty::ObjectPosition),
            initial "50% 50%",
            animate Vector,
            kinds [Position2], editor control::TEXT, damage PAINT;

        // Sampling, not sizing, and it answers for every image the element
        // paints rather than only its replaced content -- which is why it sits
        // beside the fitting rows instead of among the background ones.
        212, "image-rendering", ImageRendering -> image_rendering,
            grammar keywords!(CssProperty::ImageRendering {
                "auto" => UiImageSampler::Smooth,
                "smooth" => UiImageSampler::Smooth,
                "pixelated" => UiImageSampler::Pixelated,
            }),
            initial "auto",
            inherit yes,
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
