//! Border radius rows: identifiers 130-139.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_radius {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        130, "border-top-left-radius", BorderTopLeftRadius -> border_radius.top_left,
            grammar grammar!(parse_corner_radius => CssProperty::BorderTopLeftRadius),
            initial "0px",
            animate Length with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_radius.top_left),
                |style, value| {
                    let sync_y = style.border_radius_y.top_left == style.border_radius.top_left;
                    let next = $crate::animation::Animatable::with_animatable(&style.border_radius.top_left, value);
                    style.border_radius.top_left = next;
                    if sync_y {
                        style.border_radius_y.top_left = next;
                    }
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderTopLeftRadius(value) = declaration {
                    style.border_radius.top_left = value.x;
                    style.border_radius_y.top_left = value.y;
                }
            },
            changed |old, new| {
                old.border_radius.top_left != new.border_radius.top_left
                    || old.border_radius_y.top_left != new.border_radius_y.top_left
            },
            read |style| CssProperty::BorderTopLeftRadius(CornerRadius::elliptical(
                style.border_radius.top_left,
                style.border_radius_y.top_left,
            )),
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        131, "border-top-right-radius", BorderTopRightRadius -> border_radius.top_right,
            grammar grammar!(parse_corner_radius => CssProperty::BorderTopRightRadius),
            initial "0px",
            animate Length with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_radius.top_right),
                |style, value| {
                    let sync_y = style.border_radius_y.top_right == style.border_radius.top_right;
                    let next = $crate::animation::Animatable::with_animatable(&style.border_radius.top_right, value);
                    style.border_radius.top_right = next;
                    if sync_y {
                        style.border_radius_y.top_right = next;
                    }
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderTopRightRadius(value) = declaration {
                    style.border_radius.top_right = value.x;
                    style.border_radius_y.top_right = value.y;
                }
            },
            changed |old, new| {
                old.border_radius.top_right != new.border_radius.top_right
                    || old.border_radius_y.top_right != new.border_radius_y.top_right
            },
            read |style| CssProperty::BorderTopRightRadius(CornerRadius::elliptical(
                style.border_radius.top_right,
                style.border_radius_y.top_right,
            )),
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        132, "border-bottom-right-radius", BorderBottomRightRadius -> border_radius.bottom_right,
            grammar grammar!(parse_corner_radius => CssProperty::BorderBottomRightRadius),
            initial "0px",
            animate Length with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_radius.bottom_right),
                |style, value| {
                    let sync_y = style.border_radius_y.bottom_right == style.border_radius.bottom_right;
                    let next =
                        $crate::animation::Animatable::with_animatable(&style.border_radius.bottom_right, value);
                    style.border_radius.bottom_right = next;
                    if sync_y {
                        style.border_radius_y.bottom_right = next;
                    }
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderBottomRightRadius(value) = declaration {
                    style.border_radius.bottom_right = value.x;
                    style.border_radius_y.bottom_right = value.y;
                }
            },
            changed |old, new| {
                old.border_radius.bottom_right != new.border_radius.bottom_right
                    || old.border_radius_y.bottom_right != new.border_radius_y.bottom_right
            },
            read |style| CssProperty::BorderBottomRightRadius(CornerRadius::elliptical(
                style.border_radius.bottom_right,
                style.border_radius_y.bottom_right,
            )),
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        133, "border-bottom-left-radius", BorderBottomLeftRadius -> border_radius.bottom_left,
            grammar grammar!(parse_corner_radius => CssProperty::BorderBottomLeftRadius),
            initial "0px",
            animate Length with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_radius.bottom_left),
                |style, value| {
                    let sync_y = style.border_radius_y.bottom_left == style.border_radius.bottom_left;
                    let next =
                        $crate::animation::Animatable::with_animatable(&style.border_radius.bottom_left, value);
                    style.border_radius.bottom_left = next;
                    if sync_y {
                        style.border_radius_y.bottom_left = next;
                    }
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderBottomLeftRadius(value) = declaration {
                    style.border_radius.bottom_left = value.x;
                    style.border_radius_y.bottom_left = value.y;
                }
            },
            changed |old, new| {
                old.border_radius.bottom_left != new.border_radius.bottom_left
                    || old.border_radius_y.bottom_left != new.border_radius_y.bottom_left
            },
            read |style| CssProperty::BorderBottomLeftRadius(CornerRadius::elliptical(
                style.border_radius.bottom_left,
                style.border_radius_y.bottom_left,
            )),
            kinds [LengthPercentage], editor control::LENGTH, damage PAINT;

        }
    };
}
