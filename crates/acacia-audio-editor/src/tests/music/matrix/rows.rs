//! A rule's row, read and written back.

use acacia_audio::{Fade, FadeShape};
use acacia_audio_device::{
    event::music_switch::MusicRuleMatch, event::music_switch::MusicTransitionRule,
    event::stinger::MusicSync,
};

use super::super::super::matrix::rows::{parse_rules, rules_text};
use super::{named, rule};

#[test]
fn every_field_of_a_rule_comes_back_from_its_row() {
    let every_shape = [
        FadeShape::Linear,
        FadeShape::EaseIn,
        FadeShape::EaseOut,
        FadeShape::SCurve,
    ];
    let mut rules: Vec<MusicTransitionRule> = every_shape
        .into_iter()
        .enumerate()
        .map(|(index, shape)| MusicTransitionRule {
            sync: MusicSync::NextBeat,
            fade_out: Fade {
                seconds: index as f32 * 0.25,
                shape,
            },
            fade_in: Fade {
                seconds: 0.125,
                shape,
            },
            ..rule(named(&format!("from {index}")), MusicRuleMatch::Any)
        })
        .collect();
    let names = [
        "Wet, slick grass",
        "Any",
        "a -> b",
        "say \"when\"",
        "back\\slash",
        " edged ",
        "two\nlines",
        "equal=sign",
    ];
    for name in names {
        rules.push(MusicTransitionRule {
            sync: MusicSync::NextCue {
                name: name.to_owned(),
            },
            bridge: Some(name.to_owned()),
            destination_marker: Some(name.to_owned()),
            ..rule(named(name), named(name))
        });
    }
    rules.extend([
        rule(MusicRuleMatch::Any, MusicRuleMatch::Any),
        MusicTransitionRule {
            sync: MusicSync::NextBar,
            ..rule(MusicRuleMatch::Any, named("stone"))
        },
        MusicTransitionRule {
            sync: MusicSync::ExitCue,
            ..rule(named("stone"), MusicRuleMatch::Any)
        },
        // What the runtime refuses still reads back, so its reason can name it.
        MusicTransitionRule {
            destination_marker: Some(String::new()),
            ..rule(named("water"), named("grass"))
        },
    ]);
    let text = rules_text(&rules);
    assert_eq!(parse_rules(&text).unwrap(), rules, "{text}");
    assert_eq!(text.lines().count(), rules.len(), "one row each: {text}");
    // A word for a side is only `Any` when it is bare.
    assert!(text.contains("\"Any\" -> \"Any\""), "{text}");
    assert!(text.contains("\nAny -> Any\n"), "{text}");
}

#[test]
fn a_row_shows_only_what_differs_from_the_runtimes_defaults() {
    let row = "grass -> Any, sync=next_bar, fade_out=0.5, fade_in=0 ease_in, bridge=b, marker=m";
    let rules = parse_rules(row).unwrap();
    assert_eq!(
        rules,
        [MusicTransitionRule {
            sync: MusicSync::NextBar,
            fade_out: Fade::linear(0.5),
            fade_in: Fade {
                seconds: 0.0,
                shape: FadeShape::EaseIn,
            },
            bridge: Some("b".to_owned()),
            destination_marker: Some("m".to_owned()),
            ..rule(named("grass"), MusicRuleMatch::Any)
        }]
    );
    assert_eq!(
        rules_text(&rules),
        "grass -> Any, sync=next_bar, fade_out=0.5 linear, fade_in=0 ease_in, bridge=b, marker=m"
    );
    assert_eq!(
        parse_rules("Any -> Any").unwrap(),
        [rule(MusicRuleMatch::Any, MusicRuleMatch::Any)]
    );
    assert_eq!(
        rule(MusicRuleMatch::Any, MusicRuleMatch::Any).fade_in,
        Fade::default()
    );
    assert_eq!(rules_text(&parse_rules("Any->Any").unwrap()), "Any -> Any");
    // A row's blank lines and edges mean nothing.
    assert_eq!(parse_rules("\n  grass -> stone  \n\n").unwrap().len(), 1);
    assert_eq!(parse_rules("").unwrap(), []);
    // A label with spaces needs no quotes, and `any` is only a label.
    assert_eq!(
        parse_rules("deep water -> any").unwrap(),
        [rule(named("deep water"), named("any"))]
    );
}

#[test]
fn a_row_that_says_nothing_readable_is_refused_by_name() {
    let cases = [
        ("grass", "is not <from> -> <to>"),
        ("Wet, slick grass -> Any", "goes in double quotes"),
        ("a -> b -> c", "is not <from> -> <to>"),
        ("a -> b, sync", "is not <key>=<value>"),
        ("a -> b, when=soon", "is not sync, fade_out"),
        ("a -> b, sync=sometime", "is not immediate"),
        ("a -> b, sync=next_cue", "is not immediate"),
        ("a -> b, fade_out=fast", "is not a number"),
        ("a -> b, fade_in=1 bumpy", "is not linear"),
        ("a -> b, fade_out=-1", "negative"),
        ("\"a -> b", "is not <from> -> <to>"),
        ("\"a\" tail -> b", "closing quote"),
    ];
    for (row, part) in cases {
        let refused = parse_rules(row).unwrap_err();
        assert!(refused.to_string().contains(part), "{row}: {refused}");
    }
}
