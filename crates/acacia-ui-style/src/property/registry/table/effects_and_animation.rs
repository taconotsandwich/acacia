//! Effects and animation rows: identifiers 190-209.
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
        // transitions it starts damage whatever their own properties damage. A
        // list of (property, duration, easing) triples has no canonical payload
        // yet.
        192, "transition", Transition -> transition,
            grammar grammar!(parse_transition => CssProperty::Transition),
            initial "none",
            kinds [], editor control::TEXT, damage NONE;

        }
    };
}
