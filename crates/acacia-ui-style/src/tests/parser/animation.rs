// -----------------------------------------------------------------------
// The transition longhands and the shorthand that writes them.
// -----------------------------------------------------------------------

use acacia_curve::{Ease, StepPosition};

use crate::transition::TransitionTarget;

/// The four longhands one `transition` shorthand writes, in the order the
/// cascade applies them.
fn transition_lists(
    value: &str,
) -> (
    Vec<TransitionTarget>,
    Vec<f32>,
    Vec<Ease>,
    Vec<f32>,
) {
    let written = properties(&format!(".x {{ transition: {value}; }}"));
    let [CssProperty::TransitionProperty(targets), CssProperty::TransitionDuration(durations), CssProperty::TransitionTimingFunction(timings), CssProperty::TransitionDelay(delays)] =
        written.as_slice()
    else {
        panic!("`transition: {value}` wrote {written:?}");
    };
    (
        targets.clone(),
        durations.clone(),
        timings.clone(),
        delays.clone(),
    )
}

/// The timing functions `transition-timing-function: {value}` writes.
fn timings(value: &str) -> Vec<Ease> {
    match inline_longhand("transition-timing-function", value) {
        CssProperty::TransitionTimingFunction(timings) => timings,
        other => panic!("`transition-timing-function: {value}` wrote {other:?}"),
    }
}

/// The shorthand resets all four lists, so what it leaves out is written as
/// its own initial value rather than left as it was.
#[test]
fn the_transition_shorthand_writes_all_four_lists() {
    let (targets, durations, timings, delays) = transition_lists("opacity 0.25s");
    assert_eq!(
        targets,
        [TransitionTarget::Longhands(vec![crate::longhand_id(
            "opacity"
        )
        .expect("a canonical longhand")])]
    );
    assert_eq!(durations, [0.25]);
    assert_eq!(timings, [Ease::EASE]);
    assert_eq!(delays, [0.0]);
}

/// The components of one entry may be written in any order, and the first
/// time is the duration.
#[test]
fn the_transition_components_may_be_written_in_any_order() {
    for value in [
        "opacity 1s 2s ease-in",
        "1s opacity ease-in 2s",
        "ease-in 1s 2s opacity",
    ] {
        let (targets, durations, timings, delays) = transition_lists(value);
        assert_eq!(
            targets,
            [TransitionTarget::Longhands(vec![crate::longhand_id(
                "opacity"
            )
            .expect("a canonical longhand")])],
            "value: {value}"
        );
        assert_eq!(durations, [1.0], "value: {value}");
        assert_eq!(timings, [Ease::EASE_IN], "value: {value}");
        assert_eq!(delays, [2.0], "value: {value}");
    }
}

/// `none` is the empty property list: an element that moves nothing still says
/// how long a movement it never starts would take.
#[test]
fn transition_none_is_the_empty_property_list() {
    let (targets, durations, timings, delays) = transition_lists("none");
    assert!(targets.is_empty());
    assert_eq!(durations, [0.0]);
    assert_eq!(timings, [Ease::EASE]);
    assert_eq!(delays, [0.0]);
}

/// Each list keeps the length it was written at: pairing them up is the
/// runtime's job, not the parser's.
#[test]
fn each_transition_list_keeps_the_length_it_was_written_at() {
    let (targets, durations, timings, delays) = transition_lists("opacity 1s, color 2s linear 3s");
    assert_eq!(targets.len(), 2);
    assert_eq!(durations, [1.0, 2.0]);
    assert_eq!(timings, [Ease::EASE, Ease::Linear]);
    assert_eq!(delays, [0.0, 3.0]);
}

#[test]
fn a_transition_duration_is_read_in_seconds_whichever_unit_it_was_written_in() {
    for (value, expected) in [
        ("opacity 0.25s", 0.25),
        ("opacity 250ms", 0.25),
        ("opacity 0s", 0.0),
        ("opacity calc(125ms * 2)", 0.25),
        ("opacity min(1s, 250ms) ease-in", 0.25),
    ] {
        let (_, durations, _, _) = transition_lists(value);
        assert_eq!(durations, [expected], "value: {value}");
    }
}

#[test]
fn a_transition_whose_duration_has_no_reading_says_nothing_at_all() {
    for css in [
        ".x { transition: opacity -1s; }",
        ".x { transition: opacity 1e39s; }",
        ".x { transition: opacity 250; }",
        ".x { transition: opacity 250px; }",
        ".x { transition: opacity 1s, color -1s; }",
        ".x { transition-duration: 1s, -2s; }",
        ".x { transition-timing-function: linear, sideways; }",
    ] {
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "one entry with no reading drops the whole list: {css}"
        );
        assert_eq!(diagnostics.len(), 1, "css: {css}");
    }
}

/// A negative duration is no duration at all, but a negative delay is a
/// movement that starts already part way through.
#[test]
fn a_negative_delay_is_read_where_a_negative_duration_is_refused() {
    assert_eq!(
        inline_longhand("transition-delay", "-1s, 250ms"),
        CssProperty::TransitionDelay(vec![-1.0, 0.25])
    );
    assert!(
        presentation_declarations("transition-duration", "-1s").is_err(),
        "a movement cannot take less than no time"
    );
}

/// A name in `transition-property` is resolved while parsing, so nothing
/// downstream matches property names as strings. A shorthand stands for every
/// longhand it writes.
#[test]
fn a_transition_property_names_the_longhands_it_moves() {
    assert_eq!(
        inline_longhand("transition-property", "all"),
        CssProperty::TransitionProperty(vec![TransitionTarget::All])
    );
    assert_eq!(
        inline_longhand("transition-property", "none"),
        CssProperty::TransitionProperty(Vec::new())
    );
    assert_eq!(
        inline_longhand("transition-property", "margin"),
        CssProperty::TransitionProperty(vec![TransitionTarget::Longhands(
            crate::shorthand_longhands("margin")
        )])
    );
    assert!(
        presentation_declarations("transition-property", "opacity, sideways").is_err(),
        "a property this runtime does not implement is refused where it is written"
    );
}

// -- Easing functions ----------------------------------------------------

#[test]
fn parses_every_easing_function_the_engine_implements() {
    assert_eq!(
        timings("linear, ease, ease-in, ease-out, ease-in-out"),
        [
            Ease::Linear,
            Ease::EASE,
            Ease::EASE_IN,
            Ease::EASE_OUT,
            Ease::EASE_IN_OUT,
        ]
    );
    assert_eq!(
        timings("cubic-bezier(0.1, -0.5, 0.9, 2)"),
        [Ease::CubicBezier {
            x1: 0.1,
            y1: -0.5,
            x2: 0.9,
            y2: 2.0,
        }],
        "only the coordinates time runs along are bounded"
    );
    assert_eq!(
        timings("steps(4, jump-both)"),
        [Ease::Steps {
            count: 4,
            position: StepPosition::JumpBoth,
        }]
    );
}

/// The x coordinates of a `cubic-bezier()` are the ones time runs along, so a
/// curve that is not a function of time is refused.
#[test]
fn a_cubic_bezier_whose_time_leaves_the_unit_interval_is_refused() {
    for value in [
        "cubic-bezier(1.5, 0, 1, 1)",
        "cubic-bezier(0, 0, 2, 1)",
        "cubic-bezier(-0.1, 0, 1, 1)",
        "cubic-bezier(0, 0, 1)",
        "cubic-bezier(0, 0, 1, 1, 1)",
    ] {
        assert!(
            presentation_declarations("transition-timing-function", value).is_err(),
            "`{value}` is not a pacing"
        );
    }
}

/// `end` and `start` are the older spellings of the jump positions, and a
/// staircase always has a step to climb.
#[test]
fn a_staircase_needs_a_step_to_climb() {
    assert_eq!(
        timings("steps(1), steps(2, start), steps(2, end), steps(2, jump-none)"),
        [
            Ease::Steps {
                count: 1,
                position: StepPosition::JumpEnd,
            },
            Ease::Steps {
                count: 2,
                position: StepPosition::JumpStart,
            },
            Ease::Steps {
                count: 2,
                position: StepPosition::JumpEnd,
            },
            Ease::Steps {
                count: 2,
                position: StepPosition::JumpNone,
            },
        ],
        "`end` is the position left out, and `start`/`end` are the older spellings"
    );
    for value in [
        "steps(0)",
        "steps(-1)",
        "steps(1, jump-none)",
        "steps(2.5)",
        "steps(2, sideways)",
        "steps()",
    ] {
        assert!(
            presentation_declarations("transition-timing-function", value).is_err(),
            "`{value}` is not a staircase"
        );
    }
}

// -----------------------------------------------------------------------
// The animation longhands, the shorthand that writes them, and the
// `@keyframes` rules they name.
// -----------------------------------------------------------------------

/// The eight longhands one `animation` shorthand writes, in the order the
/// cascade applies them.
#[allow(clippy::type_complexity)]
fn animation_lists(
    value: &str,
) -> (
    Vec<Option<String>>,
    Vec<f32>,
    Vec<Ease>,
    Vec<f32>,
    Vec<IterationCount>,
    Vec<PlaybackDirection>,
    Vec<FillMode>,
    Vec<PlayState>,
) {
    let written = properties(&format!(".x {{ animation: {value}; }}"));
    let [CssProperty::AnimationName(names), CssProperty::AnimationDuration(durations), CssProperty::AnimationTimingFunction(timings), CssProperty::AnimationDelay(delays), CssProperty::AnimationIterationCount(counts), CssProperty::AnimationDirection(directions), CssProperty::AnimationFillMode(fills), CssProperty::AnimationPlayState(states)] =
        written.as_slice()
    else {
        panic!("`animation: {value}` wrote {written:?}");
    };
    (
        names.clone(),
        durations.clone(),
        timings.clone(),
        delays.clone(),
        counts.clone(),
        directions.clone(),
        fills.clone(),
        states.clone(),
    )
}

/// The names `animation-name: {value}` writes.
fn animation_names(value: &str) -> Vec<Option<String>> {
    match inline_longhand("animation-name", value) {
        CssProperty::AnimationName(names) => names,
        other => panic!("`animation-name: {value}` wrote {other:?}"),
    }
}

#[test]
fn the_animation_shorthand_writes_every_list_it_sets() {
    let (names, durations, timings, delays, counts, directions, fills, states) =
        animation_lists("2s linear 0.5s infinite alternate-reverse both paused fade");
    assert_eq!(names, [Some("fade".to_owned())]);
    assert_eq!(durations, [2.0]);
    assert_eq!(timings, [Ease::Linear]);
    assert_eq!(delays, [0.5]);
    assert_eq!(counts, [IterationCount::Infinite]);
    assert_eq!(directions, [PlaybackDirection::AlternateReverse]);
    assert_eq!(fills, [FillMode::Both]);
    assert_eq!(states, [PlayState::Paused]);
}

/// The shorthand resets all eight lists, so what it leaves out is written as
/// its own initial value rather than left as it was.
#[test]
fn the_animation_shorthand_writes_the_components_it_leaves_out_as_their_initials() {
    let (names, durations, timings, delays, counts, directions, fills, states) =
        animation_lists("fade");
    assert_eq!(names, [Some("fade".to_owned())]);
    assert_eq!(durations, [0.0]);
    assert_eq!(timings, [Ease::EASE]);
    assert_eq!(delays, [0.0]);
    assert_eq!(counts, [IterationCount::Finite(1.0)]);
    assert_eq!(directions, [PlaybackDirection::Normal]);
    assert_eq!(fills, [FillMode::None]);
    assert_eq!(states, [PlayState::Running]);
}

#[test]
fn the_first_time_an_animation_states_is_its_duration_and_the_second_its_delay() {
    let (_, durations, _, delays, ..) = animation_lists("2s 0.5s fade");
    assert_eq!((durations, delays), (vec![2.0], vec![0.5]));
    let (_, durations, _, delays, ..) = animation_lists("fade 2s");
    assert_eq!(
        (durations, delays),
        (vec![2.0], vec![0.0]),
        "one time is the duration wherever it was written"
    );
}

/// A bare identifier that spells a keyword component is that component, which
/// is how browsers read it and the only reading that leaves the keywords
/// usable at all.
#[test]
fn a_bare_keyword_in_the_shorthand_is_that_component_rather_than_a_name() {
    let (names, _, _, _, _, directions, ..) = animation_lists("1s reverse");
    assert_eq!(names, [None]);
    assert_eq!(directions, [PlaybackDirection::Reverse]);
    let (names, _, _, _, _, _, fills, _) = animation_lists("1s forwards fade");
    assert_eq!(
        (names, fills),
        (vec![Some("fade".to_owned())], vec![FillMode::Forwards]),
        "a keyword taken as a component leaves the identifier after it the name"
    );
}

/// `none` is the one spelling that is both a name and a fill mode, and it
/// names the animation: `none` is already what the fill mode starts at.
#[test]
fn none_in_the_shorthand_is_the_animation_name() {
    let (names, _, _, _, _, _, fills, _) = animation_lists("1s none");
    assert_eq!((names, fills), (vec![None], vec![FillMode::None]));
    let (names, _, _, _, _, _, fills, _) = animation_lists("1s none both");
    assert_eq!(
        (names, fills),
        (vec![None], vec![FillMode::Both]),
        "a fill mode after it is still read as one"
    );
}

#[test]
fn one_declaration_may_state_several_animations() {
    let (names, durations, _, _, _, directions, ..) =
        animation_lists("1s fade, 2s reverse slide");
    assert_eq!(names, [Some("fade".to_owned()), Some("slide".to_owned())]);
    assert_eq!(durations, [1.0, 2.0]);
    assert_eq!(
        directions,
        [PlaybackDirection::Normal, PlaybackDirection::Reverse],
        "each entry states its own components"
    );
}

#[test]
fn an_animation_shorthand_that_says_nothing_it_can_use_is_refused() {
    for value in ["", "fade slide", "1s 2s 3s", "1s #ff0000"] {
        assert!(
            presentation_declarations("animation", value).is_err(),
            "`animation: {value}` is not an animation"
        );
    }
}

/// A keyword is read as the component it spells only while that component is
/// still unwritten; after that it can only be the name, which is what CSS says
/// about a shorthand that spells one twice.
#[test]
fn a_keyword_written_twice_names_the_second_one() {
    let (names, durations, _, _, _, directions, ..) = animation_lists("1s 1s reverse reverse");
    assert_eq!(names, [Some("reverse".to_owned())]);
    assert_eq!(directions, [PlaybackDirection::Reverse]);
    assert_eq!(durations, [1.0], "the first time is the duration");
}

/// A bare number is no time and no name, so it is the one component that reads
/// one: how many runs there are.
#[test]
fn a_shorthand_that_says_only_a_number_says_how_many_runs() {
    let (names, durations, _, _, counts, ..) = animation_lists("20");
    assert_eq!(counts, [IterationCount::Finite(20.0)]);
    assert_eq!(names, [None]);
    assert_eq!(durations, [0.0], "and leaves the rest where CSS starts them");
}

#[test]
fn an_animation_name_is_an_identifier_or_a_string() {
    assert_eq!(
        animation_names("none, fade, \"slide out\""),
        [None, Some("fade".to_owned()), Some("slide out".to_owned())],
        "`none` keeps its place, because the lists pair up by index"
    );
    for value in ["initial", "inherit", "unset", "revert"] {
        assert!(
            presentation_declarations("animation-name", value).is_ok(),
            "`{value}` is a CSS-wide keyword accepted on `animation-name`"
        );
    }
    for value in ["fade, initial", "revert-layer", "fade slide", "2s"] {
        assert!(
            presentation_declarations("animation-name", value).is_err(),
            "`{value}` is not a name a `@keyframes` rule can be found by"
        );
    }
}

#[test]
fn a_run_count_is_a_number_of_runs_or_endless() {
    let counts = match inline_longhand("animation-iteration-count", "infinite, 2, 0, 0.5") {
        CssProperty::AnimationIterationCount(counts) => counts,
        other => panic!("wrote {other:?}"),
    };
    assert_eq!(
        counts,
        [
            IterationCount::Infinite,
            IterationCount::Finite(2.0),
            IterationCount::Finite(0.0),
            IterationCount::Finite(0.5),
        ]
    );
    for value in ["-1", "endless", "2s", "2 3"] {
        assert!(
            presentation_declarations("animation-iteration-count", value).is_err(),
            "`{value}` is not a number of runs"
        );
    }
}

#[test]
fn the_keyword_lists_take_the_spellings_css_gives_them() {
    assert_eq!(
        inline_longhand("animation-direction", "normal, reverse, alternate, alternate-reverse"),
        CssProperty::AnimationDirection(vec![
            PlaybackDirection::Normal,
            PlaybackDirection::Reverse,
            PlaybackDirection::Alternate,
            PlaybackDirection::AlternateReverse,
        ])
    );
    assert_eq!(
        inline_longhand("animation-fill-mode", "none, forwards, backwards, both"),
        CssProperty::AnimationFillMode(vec![
            FillMode::None,
            FillMode::Forwards,
            FillMode::Backwards,
            FillMode::Both,
        ])
    );
    assert_eq!(
        inline_longhand("animation-play-state", "running, paused"),
        CssProperty::AnimationPlayState(vec![PlayState::Running, PlayState::Paused])
    );
    for (name, value) in [
        ("animation-direction", "backwards"),
        ("animation-fill-mode", "reverse"),
        ("animation-play-state", "stopped"),
    ] {
        assert!(
            presentation_declarations(name, value).is_err(),
            "`{name}: {value}` is not one of that property's spellings"
        );
    }
}

/// A negative delay starts an animation already part way through, so it is a
/// time like any other; a negative duration is not a length of time.
#[test]
fn a_delay_may_be_negative_and_a_duration_may_not() {
    assert_eq!(
        inline_longhand("animation-delay", "-0.5s, 250ms"),
        CssProperty::AnimationDelay(vec![-0.5, 0.25])
    );
    assert!(presentation_declarations("animation-duration", "-1s").is_err());
}
