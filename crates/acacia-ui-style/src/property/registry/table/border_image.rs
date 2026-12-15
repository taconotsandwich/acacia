//! Border image rows: identifiers 140-149.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_image {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        140, "border-image-source", BorderImageSource -> border_image.source,
            grammar grammar!(parse_image_url => CssProperty::BorderImageSource),
            initial "none",
            kinds [String], editor control::TEXT, damage PAINT;

        // Slice insets and the `fill` keyword are one authored value, and neither
        // an edge-inset quadruple nor its fill flag has a canonical payload yet.
        141, "border-image-slice", BorderImageSlice -> border_image.slice,
            grammar UIGrammar::new(|input| {
                parse_border_image_slice(input).map(CssProperty::BorderImageSlice)
            }),
            initial "100%",
            apply |style: &mut ComputedStyle, declaration: &CssProperty| {
                if let CssProperty::BorderImageSlice((sides, fill)) = declaration {
                    style.border_image.slice = Clone::clone(sides);
                    style.border_image.fill = *fill;
                }
            },
            changed |old: &ComputedStyle, new: &ComputedStyle| {
                old.border_image.slice != new.border_image.slice
                    || old.border_image.fill != new.border_image.fill
            },
            read |style: &ComputedStyle| {
                CssProperty::BorderImageSlice((
                    Clone::clone(&style.border_image.slice),
                    style.border_image.fill,
                ))
            },
            kinds [], editor control::TEXT, damage PAINT;

        142, "border-image-width", BorderImageWidth -> border_image.width,
            grammar grammar!(parse_border_image_width => CssProperty::BorderImageWidth),
            initial "auto",
            kinds [], editor control::TEXT, damage PAINT;

        // `stretch` is the only repeat mode this runtime paints, so the computed
        // style stores no value for it and a declaration changes nothing.
        143, "border-image-repeat", BorderImageRepeat -> border_image,
            grammar keywords!(CssProperty::BorderImageRepeat {
                "stretch" => BorderImageRepeat::Stretch,
            }),
            initial "stretch",
            apply |_: &mut ComputedStyle, _: &CssProperty| {},
            changed |_: &ComputedStyle, _: &ComputedStyle| false,
            read |_: &ComputedStyle| CssProperty::BorderImageRepeat(BorderImageRepeat::Stretch),
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
