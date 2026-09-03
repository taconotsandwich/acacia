// -----------------------------------------------------------------------
// The transition longhands and the shorthand that writes them.
// -----------------------------------------------------------------------

use crate::transition::TransitionTarget;

/// The four longhands one `transition` shorthand writes, in the order the
/// cascade applies them.
fn transition_lists(
    value: &str,
) -> (
    Vec<TransitionTarget>,
    Vec<f32>,
    Vec<TimingFunction>,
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
fn timings(value: &str) -> Vec<TimingFunction> {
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
    assert_eq!(timings, [TimingFunction::Ease]);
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
        assert_eq!(timings, [TimingFunction::EaseIn], "value: {value}");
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
    assert_eq!(timings, [TimingFunction::Ease]);
    assert_eq!(delays, [0.0]);
}

/// Each list keeps the length it was written at: pairing them up is the
/// runtime's job, not the parser's.
#[test]
fn each_transition_list_keeps_the_length_it_was_written_at() {
    let (targets, durations, timings, delays) = transition_lists("opacity 1s, color 2s linear 3s");
    assert_eq!(targets.len(), 2);
    assert_eq!(durations, [1.0, 2.0]);
    assert_eq!(timings, [TimingFunction::Ease, TimingFunction::Linear]);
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
            TimingFunction::Linear,
            TimingFunction::Ease,
            TimingFunction::EaseIn,
            TimingFunction::EaseOut,
            TimingFunction::EaseInOut,
        ]
    );
    assert_eq!(
        timings("cubic-bezier(0.1, -0.5, 0.9, 2)"),
        [TimingFunction::CubicBezier(CubicBezier {
            x1: 0.1,
            y1: -0.5,
            x2: 0.9,
            y2: 2.0,
        })],
        "only the coordinates time runs along are bounded"
    );
    assert_eq!(
        timings("steps(4, jump-both)"),
        [TimingFunction::Steps(Steps {
            count: 4,
            position: StepPosition::JumpBoth,
        })]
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
            TimingFunction::Steps(Steps {
                count: 1,
                position: StepPosition::JumpEnd,
            }),
            TimingFunction::Steps(Steps {
                count: 2,
                position: StepPosition::JumpStart,
            }),
            TimingFunction::Steps(Steps {
                count: 2,
                position: StepPosition::JumpEnd,
            }),
            TimingFunction::Steps(Steps {
                count: 2,
                position: StepPosition::JumpNone,
            }),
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
