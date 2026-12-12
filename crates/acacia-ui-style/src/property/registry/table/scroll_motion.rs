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

        384, "anchor-name", AnchorName -> anchor_name,
            grammar grammar!(parse_anchor_name => CssProperty::AnchorName, values ["none"]),
            initial "none",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        385, "position-anchor", PositionAnchor -> position_anchor,
            grammar grammar!(parse_position_anchor => CssProperty::PositionAnchor, values ["auto", "none"]),
            initial "auto",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        386, "position-area", PositionArea -> position_area,
            grammar grammar!(parse_position_area => CssProperty::PositionArea, values [
                "none",
                "top", "top span-left", "top center", "top span-right",
                "bottom", "bottom span-left", "bottom center", "bottom span-right",
                "left", "left span-top", "left center", "left span-bottom",
                "right", "right span-top", "right center", "right span-bottom",
            ]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        387, "position-try-fallbacks", PositionTryFallbacks -> position_try_fallbacks,
            grammar grammar!(parse_position_try_fallbacks => CssProperty::PositionTryFallbacks, values [
                "none",
                "flip-block",
                "flip-inline",
                "flip-block flip-inline",
                "flip-inline flip-block",
            ]),
            initial "none",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        388, "interest-delay-start", InterestDelayStart -> interest_delay_start,
            grammar grammar!(parse_interest_delay => CssProperty::InterestDelayStart, values ["normal"]),
            initial "normal",
            inherit yes,
            kinds [Keyword, Duration], editor control::TEXT, damage NONE;

        389, "interest-delay-end", InterestDelayEnd -> interest_delay_end,
            grammar grammar!(parse_interest_delay => CssProperty::InterestDelayEnd, values ["normal"]),
            initial "normal",
            inherit yes,
            kinds [Keyword, Duration], editor control::TEXT, damage NONE;

        390, "nav-up", NavUp -> nav_up,
            grammar grammar!(parse_nav_target => CssProperty::NavUp, values ["auto"]),
            initial "auto",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        391, "nav-right", NavRight -> nav_right,
            grammar grammar!(parse_nav_target => CssProperty::NavRight, values ["auto"]),
            initial "auto",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        392, "nav-down", NavDown -> nav_down,
            grammar grammar!(parse_nav_target => CssProperty::NavDown, values ["auto"]),
            initial "auto",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        393, "nav-left", NavLeft -> nav_left,
            grammar grammar!(parse_nav_target => CssProperty::NavLeft, values ["auto"]),
            initial "auto",
            kinds [Keyword, String], editor control::TEXT, damage NONE;

        394, "scroll-snap-stop", ScrollSnapStop -> scroll_snap_stop,
            grammar keywords!(CssProperty::ScrollSnapStop {
                "normal" => ScrollSnapStop::Normal,
                "always" => ScrollSnapStop::Always,
            }),
            initial "normal",
            kinds [Keyword], editor control::KEYWORD, damage NONE;

        }
    };
}
