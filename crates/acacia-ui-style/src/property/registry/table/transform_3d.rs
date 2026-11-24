//! 3D transform rows: identifiers 440-459.
//!
//! How a box's children are seen when their transforms tilt them out of the
//! plane. Every one of them changes only what is drawn and hit, never where a
//! box is laid out, and none inherits: a perspective is the eye one box's
//! children are seen from, not something each descendant carries.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_transform_3d {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // How far in front of the box the eye its children are seen from
        // stands. `none` sees them from infinitely far away, so a tilted child
        // narrows without foreshortening.
        440, "perspective", Perspective -> perspective,
            grammar grammar!(parse_perspective => CssProperty::Perspective, values ["none"]),
            initial "none",
            kinds [Keyword, LengthPercentage], editor control::TEXT, damage PAINT;

        // Where over the box that eye stands. Percentages are of the box's own
        // border box, exactly as `transform-origin`'s are.
        441, "perspective-origin", PerspectiveOrigin -> perspective_origin,
            grammar grammar!(parse_transform_origin => CssProperty::PerspectiveOrigin),
            initial "50% 50%",
            kinds [Position2], editor control::TEXT, damage PAINT;

        // Whether a box turned away from the viewer is drawn mirrored or not
        // at all. A hidden one is not hit either.
        442, "backface-visibility", BackfaceVisibility -> backface_visibility,
            grammar keywords!(CssProperty::BackfaceVisibility {
                "visible" => BackfaceVisibility::Visible,
                "hidden" => BackfaceVisibility::Hidden,
            }),
            initial "visible",
            kinds [Keyword], editor control::KEYWORD, damage PAINT;

        }
    };
}
