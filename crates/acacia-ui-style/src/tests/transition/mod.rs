use crate::CustomProperties;
use crate::longhand_id;
use crate::property::registry;
use crate::units;

use super::*;

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UIPropertyId {
    longhand_id(css_name).expect("test names a canonical longhand")
}

/// `style` with one authored declaration applied to it the way the cascade
/// would: shorthands expanded first, every longhand they write applied.
fn declaring(mut style: ComputedStyle, name: &str, value: &str) -> ComputedStyle {
    let (declarations, diagnostics) = crate::parse_inline_style_with_diagnostics(&format!("{name}: {value}"));
    assert!(
        diagnostics.is_empty() && !declarations.is_empty(),
        "`{name}: {value}` must parse: {diagnostics:?}"
    );
    for declaration in declarations {
        let computed = declaration
            .value
            .compute(&CustomProperties::default(), &units::Context::default())
            .expect("a value that computes without an environment");
        registry::apply(&mut style, &computed.value);
    }
    style
}

/// What each entry of `style`'s transition list says, as a readable tuple.
fn declared(style: &ComputedStyle) -> Vec<(f32, f32, acacia_curve::Ease)> {
    transitions(style)
        .map(|transition| {
            (
                transition.duration_secs,
                transition.delay_secs,
                transition.timing_function,
            )
        })
        .collect()
}

/// The four lists are independent, and one entry is one index into all four.
#[test]
fn the_four_lists_are_read_at_one_index() {
    let mut style = ComputedStyle::default();
    style = declaring(style, "transition-property", "opacity, color");
    style = declaring(style, "transition-duration", "1s, 2s");
    style = declaring(style, "transition-delay", "10ms, 20ms");
    style = declaring(style, "transition-timing-function", "linear, ease-in");

    assert_eq!(
        declared(&style),
        [
            (1.0, 0.01, acacia_curve::Ease::Linear),
            (2.0, 0.02, acacia_curve::Ease::EASE_IN),
        ]
    );
}

/// `transition-property` says how many transitions there are; a list that runs
/// out is read again from its start.
#[test]
fn a_shorter_list_cycles_to_the_length_of_the_property_list() {
    let mut style = ComputedStyle::default();
    style = declaring(style, "transition-property", "opacity, color, width");
    style = declaring(style, "transition-duration", "1s, 2s");
    style = declaring(style, "transition-timing-function", "linear");

    assert_eq!(
        declared(&style),
        [
            (1.0, 0.0, acacia_curve::Ease::Linear),
            (2.0, 0.0, acacia_curve::Ease::Linear),
            (1.0, 0.0, acacia_curve::Ease::Linear),
        ]
    );
}

/// A longer list is read only as far as the properties go: a duration with no
/// property to move is nothing at all.
#[test]
fn a_longer_list_is_read_only_as_far_as_the_properties_go() {
    let mut style = ComputedStyle::default();
    style = declaring(style, "transition-property", "opacity");
    style = declaring(style, "transition-duration", "1s, 2s, 3s");

    assert_eq!(declared(&style), [(1.0, 0.0, acacia_curve::Ease::CSS_EASE)]);
}

/// An empty list is read as the value it started at, which is the value the
/// initial style holds.
#[test]
fn an_empty_list_reads_as_the_value_it_started_at() {
    let style = ComputedStyle {
        transition_property: vec![TransitionTarget::All],
        transition_duration: Vec::new(),
        transition_delay: Vec::new(),
        transition_timing_function: Vec::new(),
        ..Default::default()
    };
    assert_eq!(declared(&style), [(0.0, 0.0, acacia_curve::Ease::CSS_EASE)]);
}

/// A property named twice is moved the way the list said last.
#[test]
fn the_last_entry_naming_a_property_governs_it() {
    let mut style = ComputedStyle::default();
    style = declaring(style, "transition-property", "all, opacity");
    style = declaring(style, "transition-duration", "1s, 2s");

    let opacity = transition_for(&style, longhand("opacity")).expect("a transition for opacity");
    assert_eq!(opacity.duration_secs, 2.0);
    let color = transition_for(&style, longhand("color")).expect("`all` covers color");
    assert_eq!(color.duration_secs, 1.0);
}

#[test]
fn a_property_no_entry_names_has_no_transition() {
    let style = declaring(ComputedStyle::default(), "transition-property", "opacity");
    assert!(transition_for(&style, longhand("color")).is_none());
    assert!(transition_for(&style, longhand("opacity")).is_some());

    let none = declaring(ComputedStyle::default(), "transition-property", "none");
    assert!(transition_for(&none, longhand("opacity")).is_none());
    assert!(declared(&none).is_empty(), "`none` declares no transitions");
}

/// A shorthand name stands for every longhand it writes.
#[test]
fn a_shorthand_target_names_every_longhand_it_writes() {
    let style = declaring(ComputedStyle::default(), "transition-property", "margin");
    for id in crate::shorthand_longhands("margin") {
        assert!(
            transition_for(&style, id).is_some(),
            "`margin` covers every longhand it writes"
        );
    }
    assert!(transition_for(&style, longhand("width")).is_none());
}

/// The initial style declares a transition of everything that takes no time,
/// which is a way of saying nothing moves.
#[test]
fn the_initial_style_declares_no_movement() {
    let style = ComputedStyle::default();
    assert!(!declares_movement(&style));
    let all = transition_for(&style, longhand("opacity")).expect("`all` is the initial target");
    assert!(!all.is_movement(), "with no duration there is nothing to see");
}

/// The duration and the delay together are what decide whether there is a
/// movement: a negative delay eats into the duration, and a delay with no
/// duration is still something to wait for.
#[test]
fn an_entry_is_a_movement_only_while_there_is_time_left_in_it() {
    for (value, is_movement) in [
        ("opacity 0s", false),
        ("opacity 1s", true),
        ("opacity 1s -0.5s", true),
        ("opacity 1s -1s", false),
        ("opacity 1s -2s", false),
        ("opacity 0s 1s", true),
    ] {
        let style = declaring(ComputedStyle::default(), "transition", value);
        assert_eq!(declares_movement(&style), is_movement, "`transition: {value}`");
    }
}

#[test]
fn a_target_matches_only_the_longhands_it_names() {
    assert!(TransitionTarget::All.matches(longhand("opacity")));
    let named = TransitionTarget::Longhands(vec![longhand("opacity")]);
    assert!(named.matches(longhand("opacity")));
    assert!(!named.matches(longhand("color")));
}
