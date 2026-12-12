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
            animate Shadow with (
                |style| $crate::animation::box_shadows_to_animatable(&style.box_shadow, Some(style.color)),
                |style, value| {
                    style.box_shadow = $crate::animation::Animatable::with_animatable(&style.box_shadow, value);
                }
            ),
            kinds [ShadowList], editor control::TEXT, damage PAINT;

        // Declaring a transition changes nothing on screen by itself; the
        // transitions it starts damage whatever their own properties damage.
        // The four lists pair up by index, which is what `transition::transitions`
        // reads. Typed durations set one entry, repeated across the target list.
        193, "transition-property", TransitionProperty -> transition_property,
            grammar grammar!(parse_transition_property => CssProperty::TransitionProperty),
            initial "all",
            kinds [PropertyIdList], editor control::TEXT, damage NONE;

        194, "transition-duration", TransitionDuration -> transition_duration,
            grammar grammar!(parse_transition_duration => CssProperty::TransitionDuration),
            initial "0s",
            kinds [Duration], editor control::TEXT, damage NONE;

        195, "transition-delay", TransitionDelay -> transition_delay,
            grammar grammar!(parse_transition_delay => CssProperty::TransitionDelay),
            initial "0s",
            kinds [Duration], editor control::TEXT, damage NONE;

        196, "transition-timing-function", TransitionTimingFunction -> transition_timing_function,
            grammar grammar!(parse_transition_timing_function
                => CssProperty::TransitionTimingFunction),
            initial "ease",
            kinds [TimingFunctionList], editor control::TEXT, damage NONE;

        // Declaring an animation changes nothing on screen by itself either:
        // the timelines it starts damage whatever the properties their keys
        // move damage. The eight lists pair up by index the way the transition
        // ones do, and `animation-name` is the one that says how many there
        // are, which is why its initial value is the empty list rather than a
        // one-entry one.
        197, "animation-name", AnimationName -> animation_name,
            grammar grammar!(parse_animation_name => CssProperty::AnimationName),
            initial "none",
            kinds [AnimationNameList], editor control::TEXT, damage NONE;

        198, "animation-duration", AnimationDuration -> animation_duration,
            grammar grammar!(parse_animation_duration => CssProperty::AnimationDuration),
            initial "0s",
            kinds [Duration], editor control::TEXT, damage NONE;

        199, "animation-delay", AnimationDelay -> animation_delay,
            grammar grammar!(parse_animation_delay => CssProperty::AnimationDelay),
            initial "0s",
            kinds [Duration], editor control::TEXT, damage NONE;

        200, "animation-iteration-count", AnimationIterationCount -> animation_iteration_count,
            grammar grammar!(parse_animation_iteration_count
                => CssProperty::AnimationIterationCount),
            initial "1",
            kinds [], editor control::TEXT, damage NONE;

        201, "animation-direction", AnimationDirection -> animation_direction,
            grammar grammar!(parse_animation_direction => CssProperty::AnimationDirection),
            initial "normal",
            kinds [], editor control::TEXT, damage NONE;

        202, "animation-fill-mode", AnimationFillMode -> animation_fill_mode,
            grammar grammar!(parse_animation_fill_mode => CssProperty::AnimationFillMode),
            initial "none",
            kinds [], editor control::TEXT, damage NONE;

        203, "animation-play-state", AnimationPlayState -> animation_play_state,
            grammar grammar!(parse_animation_play_state => CssProperty::AnimationPlayState),
            initial "running",
            kinds [], editor control::TEXT, damage NONE;

        204, "animation-timing-function", AnimationTimingFunction -> animation_timing_function,
            grammar grammar!(parse_animation_timing_function
                => CssProperty::AnimationTimingFunction),
            initial "ease",
            kinds [TimingFunctionList], editor control::TEXT, damage NONE;

        }
    };
}
