use acacia_curve::Ease;

#[cfg(test)]
use acacia_ui_style::{Color, CustomProperties, LengthPercentageAuto, Sides, UiPropertyId, units};
use acacia_value::Value;

use super::*;

/// `style` with one authored declaration applied to it the way the cascade
/// would: shorthands expanded first, every longhand they write applied.
fn declaring(mut style: ComputedStyle, name: &str, value: &str) -> ComputedStyle {
    let declarations = acacia_ui_style::presentation_declarations(name, value)
        .unwrap_or_else(|_| panic!("`{name}: {value}` must parse"));
    assert!(!declarations.is_empty(), "`{name}: {value}` must write a declaration");
    for declaration in declarations {
        let computed = declaration
            .value
            .compute(&CustomProperties::default(), &units::Context::default())
            .expect("a value that computes without an environment");
        registry::apply(&mut style, &computed.value);
    }
    style
}

/// A style whose `transition` shorthand says `value`.
fn transitioning(value: &str) -> ComputedStyle {
    declaring(ComputedStyle::default(), "transition", value)
}

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UiPropertyId {
    acacia_ui_style::longhand_id(css_name).expect("test names a canonical longhand")
}

/// A movement of `property` from `start` to `end` that began at time zero.
fn moving(property: &str, start: f32, end: f32, duration_secs: f32) -> TransitionState {
    TransitionState::new(
        Segment {
            target: AnimationTarget::Longhand(longhand(property)),
            start: Value::from_f32(start),
            end: Value::from_f32(end),
            duration_secs,
            timing: Ease::Linear,
        },
        0.0,
        0.0,
    )
}

fn red() -> Color {
    Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    }
}

/// The one transition active for `property`.
fn only(active: &[TransitionState], property: &str) -> TransitionState {
    let id = longhand(property);
    let mut matching = active
        .iter()
        .filter(|state| state.segment.target.longhand() == Some(id));
    let found = matching.next().expect("a transition for this property");
    assert!(matching.next().is_none(), "one transition per property");
    found.clone()
}

// -- Starting transitions -----------------------------------------------

#[test]
fn a_declared_transition_starts_when_its_own_property_changes() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.5,
        ..transitioning("opacity 0.2s")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 1.0, false);

    assert_eq!(active.len(), 1);
    assert_eq!(active[0].segment.target.longhand(), Some(longhand("opacity")));
    assert_eq!(active[0].segment.start, Value::Float(1.0));
    assert_eq!(active[0].segment.end, Value::Float(0.5));
    assert_eq!(active[0].segment.duration_secs, 0.2);
    assert_eq!(active[0].start_time_secs, 1.0);
    assert_eq!(active[0].delay_secs, 0.0);
}

#[test]
fn a_change_nothing_declared_a_transition_for_starts_nothing() {
    let old = ComputedStyle::default();
    let undeclared = ComputedStyle {
        opacity: 0.5,
        ..Default::default()
    };
    let other_property = ComputedStyle {
        opacity: 0.5,
        ..transitioning("color 0.2s")
    };
    let no_duration = ComputedStyle {
        opacity: 0.5,
        ..transitioning("opacity 0s")
    };
    let none = ComputedStyle {
        opacity: 0.5,
        ..transitioning("none")
    };
    for new in [undeclared, other_property, no_duration, none] {
        let mut active = Vec::new();
        detect_transitions(&old, &new, &mut active, 0.0, false);
        assert!(active.is_empty(), "nothing asked for this transition");
    }
}

/// A shorthand names every longhand it writes, so `transition: border-color`
/// animates all four edges.
#[test]
fn a_shorthand_transitions_every_longhand_it_writes() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        border_color: Sides::all(red()),
        ..transitioning("border-color 0.2s")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let animated: Vec<UiPropertyId> = active
        .iter()
        .map(|active| active.segment.target.longhand().unwrap())
        .collect();
    assert_eq!(animated, acacia_ui_style::shorthand_longhands("border-color"));
}

#[test]
fn all_transitions_every_interpolating_property_that_changed() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.5,
        color: red(),
        ..transitioning("all 0.2s")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let animated: Vec<UiPropertyId> = active
        .iter()
        .map(|active| active.segment.target.longhand().unwrap())
        .collect();
    assert_eq!(animated, [longhand("color"), longhand("opacity")]);
}

/// `auto` has no pixel value this frame, so there is nothing to move from.
#[test]
fn a_value_with_no_pixel_form_starts_no_transition() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        width: LengthPercentageAuto::Px(100.0),
        ..transitioning("width 1s")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);
    assert!(active.is_empty(), "`auto` cannot be interpolated");

    let sized = ComputedStyle {
        width: LengthPercentageAuto::Px(50.0),
        ..Default::default()
    };
    detect_transitions(&sized, &new, &mut active, 0.0, false);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].segment.start, Value::Float(50.0));
    assert_eq!(active[0].segment.end, Value::Float(100.0));
}

/// A discrete longhand has no value to blend, so it changes at once however it
/// is listed. Nothing else it is listed beside is held back by it.
#[test]
fn a_discrete_property_changes_at_once() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        visibility: acacia_ui_style::property::Visibility::Hidden,
        opacity: 0.5,
        ..transitioning("all 1s")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let animated: Vec<UiPropertyId> = active
        .iter()
        .map(|active| active.segment.target.longhand().unwrap())
        .collect();
    assert_eq!(animated, [longhand("opacity")]);
}

/// A reader who asked for less motion is given the value, and anything already
/// moving stops where the cascade puts it.
#[test]
fn reduced_motion_gives_the_value_rather_than_the_movement() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.5,
        ..transitioning("opacity 1s")
    };
    let mut active = vec![moving("color", 0.0, 1.0, 1.0)];
    detect_transitions(&old, &new, &mut active, 0.0, true);
    assert!(active.is_empty(), "nothing moves for a reader who asked");
}

// -- What a restyle stops -------------------------------------------------

/// A movement the new style no longer declares is handed back as stopped, and
/// one it leaves alone is not.
#[test]
fn a_restyle_answers_the_movements_it_stopped() {
    let old = ComputedStyle::default();
    let new = transitioning("opacity 1s");
    let mut active = vec![moving("color", 0.0, 1.0, 1.0), moving("opacity", 1.0, 1.0, 1.0)];
    let stopped = detect_transitions(&old, &new, &mut active, 0.5, false);
    assert_eq!(only(&stopped, "color").segment.end, Value::Float(1.0));
    assert_eq!(stopped.len(), 1);
    assert_eq!(only(&active, "opacity").segment.end, Value::Float(1.0));
}

/// A movement replaced by a new one toward somewhere else is stopped too.
#[test]
fn a_restyle_answers_the_movement_it_replaced() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.5,
        ..transitioning("opacity 1s")
    };
    let mut active = vec![moving("opacity", 1.0, 0.0, 1.0)];
    let stopped = detect_transitions(&old, &new, &mut active, 0.5, false);
    assert_eq!(only(&stopped, "opacity").segment.end, Value::Float(0.0));
    assert_eq!(only(&active, "opacity").segment.end, Value::Float(0.5));
}

/// Everything moving stops for a reader who asked for less motion.
#[test]
fn reduced_motion_answers_every_movement_as_stopped() {
    let old = ComputedStyle::default();
    let new = transitioning("opacity 1s");
    let mut active = vec![moving("color", 0.0, 1.0, 1.0)];
    let stopped = detect_transitions(&old, &new, &mut active, 0.0, true);
    assert_eq!(stopped.len(), 1);
    assert!(active.is_empty());
}

// -- Beginning and finishing ----------------------------------------------

/// A movement begins once, on the first moment seen past its delay, however
/// often it is asked.
#[test]
fn a_movement_begins_once_after_its_delay() {
    let mut state = moving("opacity", 0.0, 1.0, 1.0);
    state.delay_secs = 0.5;
    assert!(!state.begins(0.25), "still waiting");
    assert!(!state.begun());
    assert!(state.begins(0.75));
    assert!(state.begun());
    assert!(!state.begins(1.0), "it began once");
    assert!(state.begun());
}

/// A movement that starts part way through, from a negative delay, has begun
/// the first time it is asked.
#[test]
fn a_negative_delay_has_begun_at_once() {
    let mut state = moving("opacity", 0.0, 1.0, 1.0);
    state.delay_secs = -0.25;
    assert!(state.begins(0.0));
}

/// A movement finishes when it reaches its end value, not before, and not
/// while it is still waiting out its delay.
#[test]
fn a_movement_finishes_on_reaching_its_end() {
    let mut state = moving("opacity", 0.0, 1.0, 1.0);
    state.delay_secs = 0.5;
    assert!(!state.finished(0.25));
    assert!(!state.finished(1.25));
    assert!(state.finished(1.5));
    assert!(state.finished(3.0));
}

/// A movement that takes no time has finished as soon as it begins.
#[test]
fn a_movement_of_no_duration_finishes_on_beginning() {
    let state = moving("opacity", 0.0, 1.0, 0.0);
    assert!(state.finished(0.0));
}

// -- Reading the four lists ---------------------------------------------

/// The lists are read at one index and cycle, so two properties and one
/// duration give both properties that duration.
#[test]
fn the_lists_are_paired_by_index_and_cycle() {
    let old = ComputedStyle::default();
    let mut new = ComputedStyle {
        opacity: 0.5,
        color: red(),
        ..Default::default()
    };
    new = declaring(new, "transition-property", "opacity, color");
    new = declaring(new, "transition-duration", "1s, 2s");
    new = declaring(new, "transition-delay", "0.5s");
    new = declaring(new, "transition-timing-function", "linear, ease-in");

    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let opacity = only(&active, "opacity");
    assert_eq!(opacity.segment.duration_secs, 1.0);
    assert_eq!(opacity.delay_secs, 0.5);
    assert_eq!(opacity.segment.timing, Ease::Linear);

    let color = only(&active, "color");
    assert_eq!(color.segment.duration_secs, 2.0);
    assert_eq!(color.delay_secs, 0.5);
    assert_eq!(color.segment.timing, Ease::EASE_IN);
}

/// A property named twice is moved the way the list said last.
#[test]
fn the_last_entry_naming_a_property_governs_it() {
    let old = ComputedStyle::default();
    let mut new = ComputedStyle {
        opacity: 0.5,
        ..Default::default()
    };
    new = declaring(new, "transition-property", "all, opacity");
    new = declaring(new, "transition-duration", "1s, 2s");

    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);
    assert_eq!(only(&active, "opacity").segment.duration_secs, 2.0);
}

// -- Delays --------------------------------------------------------------

/// A delayed movement holds the value it started from until the wait is over.
#[test]
fn a_delay_holds_the_starting_value_until_it_is_over() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s 0.5s linear")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let state = only(&active, "opacity");
    assert_eq!(state.delay_secs, 0.5);
    assert_eq!(state.elapsed(0.25), -0.25);
    assert_eq!(
        state.segment.value_at(state.elapsed(0.25)),
        Value::Float(1.0),
        "the wait shows the value the movement starts from"
    );
    assert_eq!(
        state.segment.value_at(state.elapsed(1.0)),
        Value::Float(0.5),
        "half a second after the wait, a one second fade is half done"
    );
}

/// A negative delay starts the movement already part way through: the time it
/// asks for has already passed.
#[test]
fn a_negative_delay_starts_the_movement_part_way_through() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s -0.25s linear")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let state = only(&active, "opacity");
    assert_eq!(state.delay_secs, -0.25);
    assert_eq!(state.elapsed(0.0), 0.25);
    assert_eq!(state.segment.value_at(state.elapsed(0.0)), Value::Float(0.75));
}

/// A negative delay as long as the duration leaves nothing to show.
#[test]
fn a_negative_delay_that_uses_the_duration_up_applies_at_once() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s -1s linear")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);
    assert!(active.is_empty(), "the movement would already be over");
}

/// A delay with no duration is still something to wait for: the change is what
/// happens when the wait is over.
#[test]
fn a_delayed_change_with_no_duration_waits_and_then_applies() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 0s 1s")
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);

    let state = only(&active, "opacity");
    assert_eq!(state.segment.duration_secs, 0.0);
    assert_eq!(state.delay_secs, 1.0);
    assert_eq!(state.segment.value_at(state.elapsed(0.5)), Value::Float(1.0));
    assert_eq!(state.segment.value_at(state.elapsed(1.0)), Value::Float(0.0));
}

// -- Interruption --------------------------------------------------------

#[test]
fn a_restyle_that_changes_nothing_leaves_the_movement_alone() {
    let mut active = vec![moving("opacity", 1.0, 0.0, 1.0)];
    // What is on screen halfway through is 0.5, but where the movement is
    // going has not changed, so it keeps going.
    let old = ComputedStyle {
        opacity: 0.5,
        ..Default::default()
    };
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s linear")
    };
    detect_transitions(&old, &new, &mut active, 0.5, false);

    let state = only(&active, "opacity");
    assert_eq!(state.start_time_secs, 0.0, "the movement was not restarted");
    assert_eq!(state.segment.start, Value::Float(1.0));
}

/// A movement sent somewhere new starts from what is on screen and takes a
/// full duration to get there.
#[test]
fn an_interruption_starts_from_the_value_on_screen() {
    let mut active = vec![moving("opacity", 0.0, 1.0, 1.0)];
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.25,
        ..transitioning("opacity 1s linear")
    };
    detect_transitions(&old, &new, &mut active, 0.5, false);

    let state = only(&active, "opacity");
    assert_eq!(state.segment.start, Value::Float(0.5));
    assert_eq!(state.segment.end, Value::Float(0.25));
    assert_eq!(state.segment.duration_secs, 1.0);
    assert_eq!(state.start_time_secs, 0.5);
}

/// A movement nothing declares any more stops where the cascade puts it.
#[test]
fn a_movement_the_new_style_does_not_declare_is_cancelled() {
    let mut active = vec![moving("opacity", 0.0, 1.0, 1.0)];
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.25,
        ..transitioning("color 1s")
    };
    detect_transitions(&old, &new, &mut active, 0.5, false);
    assert!(active.is_empty(), "nothing declares this movement now");
}

// -- Reversal ------------------------------------------------------------

#[test]
fn reversing_a_transition_starts_from_the_value_on_screen() {
    let mut active = vec![moving("opacity", 0.0, 1.0, 1.0)];
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s linear")
    };

    // Half a second into a linear fade in, the value on screen is 0.5.
    detect_transitions(&old, &new, &mut active, 0.5, false);

    let state = only(&active, "opacity");
    assert_eq!(state.segment.start, Value::Float(0.5));
    assert_eq!(state.segment.end, Value::Float(0.0));
    assert_eq!(state.start_time_secs, 0.5);
}

/// Undoing a movement takes as long as what there is to undo, so a pointer
/// moved on and off an element does not leave the value drifting.
#[test]
fn reversing_shortens_the_movement_by_what_is_left_to_undo() {
    let mut active = vec![moving("opacity", 0.0, 1.0, 1.0)];
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s -0.5s linear")
    };
    detect_transitions(&old, &new, &mut active, 0.25, false);

    let state = only(&active, "opacity");
    assert_eq!(state.segment.duration_secs, 0.25);
    assert_eq!(
        state.delay_secs, -0.125,
        "a negative delay is shortened with the duration it belongs to"
    );
}

/// The shortening compounds: reversing a reversal is measured against what is
/// actually left of the original movement.
#[test]
fn reversing_a_reversal_is_measured_against_what_is_left() {
    let mut active = vec![moving("opacity", 0.0, 1.0, 1.0)];
    let old = ComputedStyle::default();
    let back = ComputedStyle {
        opacity: 0.0,
        ..transitioning("opacity 1s linear")
    };
    let forward = ComputedStyle {
        opacity: 1.0,
        ..transitioning("opacity 1s linear")
    };

    // A quarter of the way in, reverse: a quarter of a second to undo.
    detect_transitions(&old, &back, &mut active, 0.25, false);
    assert_eq!(only(&active, "opacity").segment.duration_secs, 0.25);

    // Halfway through that, reverse again. An eighth of the original movement
    // has been undone, so seven eighths of it is left to redo.
    detect_transitions(&old, &forward, &mut active, 0.375, false);
    let state = only(&active, "opacity");
    assert_eq!(state.segment.start, Value::Float(0.125));
    assert_eq!(state.segment.end, Value::Float(1.0));
    assert_eq!(state.segment.duration_secs, 0.875);
}

#[test]
fn transition_property_moves_and_cancels_material_properties() {
    let mut old = transitioning("material-mix 1s linear");
    old.material_properties.insert("mix".to_owned(), Value::Float(0.0));
    let mut new = transitioning("material-mix 1s linear");
    new.material_properties.insert("mix".to_owned(), Value::Float(1.0));

    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0, false);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].segment.target.material_property(), Some("mix"));
    assert_eq!(active[0].segment.value_at(0.25), Value::Float(0.25));

    let mut style = ComputedStyle::default();
    let sample = acacia_ui_style::animation::sample(&mut style, &active[0].segment, 0.5);
    assert!(sample.running);
    assert_eq!(style.material_properties.get("mix"), Some(&Value::Float(0.5)));
}

#[test]
fn animation_state_restores_absent_material_property_back_to_none() {
    let rule =
        acacia_ui_style::parse_stylesheet("@keyframes k { 0% { material-mix: 0.2; } 100% { material-mix: 0.8; } }")
            .unwrap()
            .keyframes
            .into_iter()
            .next()
            .unwrap();
    let anim = acacia_ui_style::keyframes::Animation {
        name: Some("k"),
        duration_secs: 1.0,
        delay_secs: 0.0,
        iteration_count: acacia_ui_style::property::IterationCount::Finite(1.0),
        direction: acacia_ui_style::property::PlaybackDirection::Normal,
        fill: acacia_ui_style::property::FillMode::None,
        timing_function: Ease::Linear,
        play_state: acacia_ui_style::property::PlayState::Running,
    };
    let rest = ComputedStyle::default();
    let timeline = acacia_ui_style::keyframes::compile(&rule, &anim, &rest, &units::Context::default());
    let state = crate::animation::AnimationState::new("k", timeline, 0.0).against(&rest);

    let mut runtime = rest.clone();
    runtime.material_properties.insert("mix".to_owned(), Value::Float(0.5));
    state.restore(&mut runtime);
    assert!(!runtime.material_properties.contains_key("mix"));
}
