//! Event delivery and scroll motion rows: identifiers 380-399.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_scroll_motion {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        380, "scroll-behavior", ScrollBehavior -> scroll_behavior,
            grammar keywords!(CssProperty::ScrollBehavior {
                "auto" => ScrollBehavior::Auto,
                "smooth" => ScrollBehavior::Smooth,
            }),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        381, "scroll-snap-type", ScrollSnapType -> scroll_snap_type,
            grammar grammar!(parse_scroll_snap_type => CssProperty::ScrollSnapType),
            initial "none",
            kinds [], editor control::TEXT, damage NONE;

        382, "scroll-snap-align", ScrollSnapAlign -> scroll_snap_align,
            grammar grammar!(parse_scroll_snap_align => CssProperty::ScrollSnapAlign),
            initial "none",
            kinds [], editor control::TEXT, damage NONE;

        383, "overflow-anchor", OverflowAnchor -> overflow_anchor,
            grammar keywords!(CssProperty::OverflowAnchor {
                "auto" => OverflowAnchor::Auto,
                "none" => OverflowAnchor::None,
            }),
            initial "auto",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        }
    };
}
