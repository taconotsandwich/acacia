//! Border color rows: identifiers 120-129.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_border_color {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        120, "border-top-color", BorderTopColor -> border_color.top,
            grammar grammar!(parse_color_or_current => CssProperty::BorderTopColor, values ["currentcolor"]),
            initial "currentcolor",
            animate Color with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_color.top),
                |style, value| {
                    style.border_color_current.top = false;
                    style.border_color.top =
                        $crate::animation::Animatable::with_animatable(&style.border_color.top, value);
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderTopColor(value) = declaration {
                    match value {
                        ColorOrCurrent::CurrentColor => {
                            style.border_color_current.top = true;
                            style.border_color.top = style.color;
                        }
                        ColorOrCurrent::Color(color) => {
                            style.border_color_current.top = false;
                            style.border_color.top = *color;
                        }
                    }
                }
            },
            changed |old, new| {
                old.border_color.top != new.border_color.top
                    || old.border_color_current.top != new.border_color_current.top
            },
            read |style| CssProperty::BorderTopColor(if style.border_color_current.top {
                ColorOrCurrent::CurrentColor
            } else {
                ColorOrCurrent::Color(style.border_color.top)
            }),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        121, "border-right-color", BorderRightColor -> border_color.right,
            grammar grammar!(parse_color_or_current => CssProperty::BorderRightColor, values ["currentcolor"]),
            initial "currentcolor",
            animate Color with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_color.right),
                |style, value| {
                    style.border_color_current.right = false;
                    style.border_color.right =
                        $crate::animation::Animatable::with_animatable(&style.border_color.right, value);
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderRightColor(value) = declaration {
                    match value {
                        ColorOrCurrent::CurrentColor => {
                            style.border_color_current.right = true;
                            style.border_color.right = style.color;
                        }
                        ColorOrCurrent::Color(color) => {
                            style.border_color_current.right = false;
                            style.border_color.right = *color;
                        }
                    }
                }
            },
            changed |old, new| {
                old.border_color.right != new.border_color.right
                    || old.border_color_current.right != new.border_color_current.right
            },
            read |style| CssProperty::BorderRightColor(if style.border_color_current.right {
                ColorOrCurrent::CurrentColor
            } else {
                ColorOrCurrent::Color(style.border_color.right)
            }),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        122, "border-bottom-color", BorderBottomColor -> border_color.bottom,
            grammar grammar!(parse_color_or_current => CssProperty::BorderBottomColor, values ["currentcolor"]),
            initial "currentcolor",
            animate Color with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_color.bottom),
                |style, value| {
                    style.border_color_current.bottom = false;
                    style.border_color.bottom =
                        $crate::animation::Animatable::with_animatable(&style.border_color.bottom, value);
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderBottomColor(value) = declaration {
                    match value {
                        ColorOrCurrent::CurrentColor => {
                            style.border_color_current.bottom = true;
                            style.border_color.bottom = style.color;
                        }
                        ColorOrCurrent::Color(color) => {
                            style.border_color_current.bottom = false;
                            style.border_color.bottom = *color;
                        }
                    }
                }
            },
            changed |old, new| {
                old.border_color.bottom != new.border_color.bottom
                    || old.border_color_current.bottom != new.border_color_current.bottom
            },
            read |style| CssProperty::BorderBottomColor(if style.border_color_current.bottom {
                ColorOrCurrent::CurrentColor
            } else {
                ColorOrCurrent::Color(style.border_color.bottom)
            }),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        123, "border-left-color", BorderLeftColor -> border_color.left,
            grammar grammar!(parse_color_or_current => CssProperty::BorderLeftColor, values ["currentcolor"]),
            initial "currentcolor",
            animate Color with (
                |style| $crate::animation::Animatable::to_animatable(&style.border_color.left),
                |style, value| {
                    style.border_color_current.left = false;
                    style.border_color.left =
                        $crate::animation::Animatable::with_animatable(&style.border_color.left, value);
                }
            ),
            apply |style, declaration| {
                if let CssProperty::BorderLeftColor(value) = declaration {
                    match value {
                        ColorOrCurrent::CurrentColor => {
                            style.border_color_current.left = true;
                            style.border_color.left = style.color;
                        }
                        ColorOrCurrent::Color(color) => {
                            style.border_color_current.left = false;
                            style.border_color.left = *color;
                        }
                    }
                }
            },
            changed |old, new| {
                old.border_color.left != new.border_color.left
                    || old.border_color_current.left != new.border_color_current.left
            },
            read |style| CssProperty::BorderLeftColor(if style.border_color_current.left {
                ColorOrCurrent::CurrentColor
            } else {
                ColorOrCurrent::Color(style.border_color.left)
            }),
            kinds [Keyword, Color], editor control::COLOR, damage PAINT;

        }
    };
}
