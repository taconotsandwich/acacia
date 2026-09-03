//! Effects and animation rows: identifiers 190-209.
//!
//! 192 was the single `transition` property the four transition longhands
//! replaced; a retired identifier is never reused.
//!
//! The rows expand at the table root, so they read the names it imports.

macro_rules! rows_effects_and_animation {
    ($cb:ident [$($rest:ident),*] $($rows:tt)*) => {
        $cb! { [$($rest),*] $($rows)*

        // A transition on opacity is handed to the compositor; a cascade change
        // still repaints, because the paint cache bakes opacity into its
        // instances.
        190, "opacity", Opacity -> opacity,
            grammar grammar!(parse_number => CssProperty::Opacity),
            initial "1",
            animate Number,
            kinds [Number], editor control::UNIT, damage PAINT | COMPOSITE;

        191, "box-shadow", BoxShadow -> box_shadow,
            grammar grammar!(parse_box_shadow => CssProperty::BoxShadow),
            initial "none",
            kinds [ShadowList], editor control::TEXT, damage PAINT;

        // Declaring a transition changes nothing on screen by itself; the
        // transitions it starts damage whatever their own properties damage.
        // The four lists pair up by index, which is what `transition::transitions`
        // reads; a list of animation targets has no canonical payload yet, and
        // neither does a list of durations.
        193, "transition-property", TransitionProperty -> transition_property,
            grammar grammar!(parse_transition_property => CssProperty::TransitionProperty),
            initial "all",
            kinds [], editor control::TEXT, damage NONE;

        194, "transition-duration", TransitionDuration -> transition_duration,
            grammar grammar!(parse_transition_duration => CssProperty::TransitionDuration),
            initial "0s",
            kinds [], editor control::TEXT, damage NONE;

        195, "transition-delay", TransitionDelay -> transition_delay,
            grammar grammar!(parse_transition_delay => CssProperty::TransitionDelay),
            initial "0s",
            kinds [], editor control::TEXT, damage NONE;

        196, "transition-timing-function", TransitionTimingFunction -> transition_timing_function,
            grammar grammar!(parse_transition_timing_function
                => CssProperty::TransitionTimingFunction),
            initial "ease",
            kinds [TimingFunctionList], editor control::TEXT, damage NONE;

        }
    };
}
