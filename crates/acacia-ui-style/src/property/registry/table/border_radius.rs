//! Border radius rows: identifiers 130-139.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_radius {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        130, "border-top-left-radius", BorderTopLeftRadius -> border_radius.top_left,
            grammar grammar!(parse_length_percentage => CssProperty::BorderTopLeftRadius),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        131, "border-top-right-radius", BorderTopRightRadius -> border_radius.top_right,
            grammar grammar!(parse_length_percentage => CssProperty::BorderTopRightRadius),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        132, "border-bottom-right-radius", BorderBottomRightRadius -> border_radius.bottom_right,
            grammar grammar!(parse_length_percentage => CssProperty::BorderBottomRightRadius),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        133, "border-bottom-left-radius", BorderBottomLeftRadius -> border_radius.bottom_left,
            grammar grammar!(parse_length_percentage => CssProperty::BorderBottomLeftRadius),
            initial "0px",
            animate Length,
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        }
    };
}
