//! Filter rows: identifiers 270-279.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_filter {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A filter reads a drawn subtree and writes one, so it damages paint
        // and nothing else: the boxes keep the room and the positions they
        // were given even when a blur spreads their ink well outside them.
        270, "filter", Filter -> filter,
            grammar grammar!(parse_filter => CssProperty::Filter),
            initial "none",
            animate Filter with (
                |style| $crate::animation::filter_list_to_animatable(&style.filter, Some(style.color)),
                |style, value| {
                    style.filter = $crate::animation::Animatable::with_animatable(&style.filter, value);
                }
            ),
            kinds [FilterList], editor control::TEXT, damage PAINT;

        271, "backdrop-filter", BackdropFilter -> backdrop_filter,
            grammar grammar!(parse_filter => CssProperty::BackdropFilter),
            initial "none",
            animate Filter with (
                |style| $crate::animation::filter_list_to_animatable(&style.backdrop_filter, Some(style.color)),
                |style, value| {
                    style.backdrop_filter =
                        $crate::animation::Animatable::with_animatable(&style.backdrop_filter, value);
                }
            ),
            kinds [FilterList], editor control::TEXT, damage PAINT;

        }
    };
}
