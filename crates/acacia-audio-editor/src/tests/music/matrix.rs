//! The transition matrix on the text it saves: what is written beside the rest of
//! the file, what is refused, and how a label's rename carries over.

#[path = "matrix/engine.rs"]
mod engine;
#[path = "matrix/order.rs"]
mod order;
#[path = "matrix/rows.rs"]
mod rows;

use acacia_audio::{AudioEventDefinition, Fade, FadeShape, Instrument, ParameterKind};
use acacia_audio_device::{
    event::music_switch::MusicRuleMatch, event::music_switch::MusicSwitchContainer,
    event::music_switch::MusicTransitionRule, event::stinger::MusicSync, event::stinger::Stinger,
    event::switch::SwitchCase,
};

use super::super::matrix::rows::{parse_rules, rules_text};
use super::super::matrix::{
    CASES, CHILD_INHERIT_BUS, CHILD_INHERIT_PARAMETERS, CHILD_PARAMETERS, DEFAULT, PARAMETER,
    Pending, RULES, apply_click, apply_edits, apply_text, make, uncased_text,
};
use super::schedule::every_instrument;
use super::{authored, event_playing, parse};
use crate::event::{relabel_cases, rename_label};

pub(super) const GRASS: &str = "project://assets/audio/combat.acaciadata";
pub(super) const STONE: &str = "project://assets/audio/brick.acaciadata";
pub(super) const BRIDGE: &str = "project://assets/audio/speech.acaciadata";
/// A document a person can have open: comments, a parameter, cases and a stinger
/// that is no business of this panel's.
const MATRIX: &str = r#"# The score.
type = "acacia.audio.audioevent"
name = "music"
bus = "Master"
priority = 128
max_instances = 32
stealing = "oldest"

[[parameters]]
name = "surface"

[parameters.kind]
type = "labeled"
labels = ["grass", "stone", "water", "nothing"]
default = 0

[instrument]
type = "music_switch"
parameter = "surface"

[instrument.child]
inherit_bus = true

[instrument.child.parameters]
weight = 0.5

[[instrument.cases]]
label = "grass"
event = "project://assets/audio/combat.acaciadata"

[[instrument.cases]]
label = "stone"
event = "project://assets/audio/brick.acaciadata"

[[instrument.cases]]
label = "water"
event = "project://assets/audio/speech.acaciadata"

[[instrument.stingers.entries]]
trigger = "hit"
event = "project://assets/audio/underwater.acaciadata"
dont_repeat_seconds = 0.5

[instrument.stingers.entries.sync]
type = "next_beat"
"#;

pub(super) fn text_of(id: &str, text: &str) -> Pending {
    Pending::from([(id.to_owned(), text.to_owned())])
}

/// `MATRIX` after the panel took `pending`, by the merge a stage makes.
pub(super) fn typed(pending: &Pending) -> String {
    authored(MATRIX, |event| {
        apply_edits(event, pending, |_| Ok(())).unwrap();
    })
}

pub(super) fn switch_of(event: &AudioEventDefinition) -> &MusicSwitchContainer {
    match &event.instrument {
        Instrument::MusicSwitch(switch) => switch,
        other => panic!("{other:?} is not a music switch"),
    }
}

pub(super) fn named(label: &str) -> MusicRuleMatch {
    MusicRuleMatch::Case {
        label: label.to_owned(),
    }
}

pub(super) fn rule(from: MusicRuleMatch, to: MusicRuleMatch) -> MusicTransitionRule {
    MusicTransitionRule {
        from,
        to,
        sync: MusicSync::Immediate,
        fade_out: Fade::NONE,
        fade_in: Fade::NONE,
        bridge: None,
        destination_marker: None,
    }
}

pub(super) fn surfaces(rules: Vec<MusicTransitionRule>) -> MusicSwitchContainer {
    MusicSwitchContainer {
        parameter: "surface".to_owned(),
        cases: ["grass", "stone", "water"]
            .map(|label| SwitchCase {
                label: label.to_owned(),
                event: format!("{label}.event"),
            })
            .into(),
        default_event: Some("default.event".to_owned()),
        rules,
        stingers: Default::default(),
        child: Default::default(),
    }
}

pub(super) fn labels() -> Vec<String> {
    ["grass", "stone", "water", "nothing"]
        .map(String::from)
        .into()
}

#[test]
fn saved_rules_reopen_as_typed_beside_all_the_panel_left_alone() {
    let rows = "Any -> Any, sync=next_bar\n\"grass\" -> stone, sync=next_beat, fade_out=0.25 s_curve, fade_in=0.5 ease_out, bridge=project://assets/audio/speech.acaciadata, marker=mid\nwater -> Any, sync=exit_cue";
    let saved = typed(&text_of(RULES, rows));
    assert!(saved.starts_with("# The score.\n"), "{saved}");
    let reopened = parse(&saved);
    let before: AudioEventDefinition = toml::from_str(MATRIX).unwrap();
    let switch = switch_of(&reopened);
    assert_eq!(switch.rules.len(), 3);
    assert_eq!(
        switch.rules[1],
        MusicTransitionRule {
            sync: MusicSync::NextBeat,
            fade_out: Fade {
                seconds: 0.25,
                shape: FadeShape::SCurve,
            },
            fade_in: Fade {
                seconds: 0.5,
                shape: FadeShape::EaseOut,
            },
            bridge: Some(BRIDGE.to_owned()),
            destination_marker: Some("mid".to_owned()),
            ..rule(named("grass"), named("stone"))
        }
    );
    // The rows read back are the rows typed, in the row's own spelling.
    assert_eq!(
        rules_text(&switch.rules),
        rows.replace("\"grass\"", "grass")
    );
    assert_eq!(
        switch.stingers.entries,
        [Stinger {
            trigger: "hit".to_owned(),
            event: "project://assets/audio/underwater.acaciadata".to_owned(),
            sync: MusicSync::NextBeat,
            dont_repeat_seconds: 0.5,
        }]
    );
    assert_eq!(switch.stingers, switch_of(&before).stingers);
    assert_eq!(switch.child, switch_of(&before).child);
    assert_eq!(switch.cases, switch_of(&before).cases);
    // Writing what reopened changes no byte.
    let again = authored(&saved, |event| {
        let rows = rules_text(&switch_of(event).rules);
        apply_edits(event, &text_of(RULES, &rows), |_| Ok(())).unwrap();
    });
    assert_eq!(again, saved);

    // No rules left: the table goes from the file, and only it.
    let cleared = authored(&saved, |event| {
        apply_edits(event, &text_of(RULES, ""), |_| Ok(())).unwrap();
    });
    assert!(!cleared.contains("instrument.rules"), "{cleared}");
    assert_eq!(switch_of(&parse(&cleared)).stingers, switch.stingers);
}

#[test]
fn every_other_field_of_the_switch_reaches_the_file_and_comes_back() {
    let saved = authored(MATRIX, |event| {
        let pending = Pending::from([
            (
                CASES.to_owned(),
                format!("grass = {GRASS}\nstone = {STONE}"),
            ),
            (DEFAULT.to_owned(), format!(" {BRIDGE} ")),
            (
                CHILD_PARAMETERS.to_owned(),
                "fixed=0.25, weight=1".to_owned(),
            ),
        ]);
        apply_edits(event, &pending, |_| Ok(())).unwrap();
        apply_click(event, CHILD_INHERIT_PARAMETERS).unwrap();
        apply_click(event, CHILD_INHERIT_BUS).unwrap();
    });
    let reopened = parse(&saved);
    let switch = switch_of(&reopened);
    assert_eq!(switch.parameter, "surface");
    assert_eq!(switch.cases.len(), 2);
    assert_eq!(switch.cases[1].event, STONE);
    assert_eq!(switch.default_event.as_deref(), Some(BRIDGE));
    assert_eq!(switch.child.parameters["fixed"], 0.25);
    assert_eq!(switch.child.parameters["weight"], 1.0);
    assert!(switch.child.inherit_parameters);
    assert!(!switch.child.inherit_bus);
    assert_eq!(
        uncased_text(&reopened, switch),
        "No case for water; nothing: the default plays."
    );

    let no_default = authored(&saved, |event| {
        apply_edits(event, &text_of(DEFAULT, "  "), |_| Ok(())).unwrap();
    });
    let reopened = parse(&no_default);
    let switch = switch_of(&reopened);
    assert_eq!(switch.default_event, None);
    assert_eq!(
        uncased_text(&reopened, switch),
        "No case for water; nothing: nothing plays."
    );
    assert!(!no_default.contains("default_event"), "{no_default}");
}

#[test]
fn an_edit_the_runtime_refuses_comes_back_as_its_reason() {
    let cases = [
        (
            RULES,
            "grass -> stone\nAny -> Any\ngrass -> stone, sync=next_bar",
            "another rule already covers this from and to",
        ),
        (
            RULES,
            "gravel -> Any",
            "'gravel' is not a case of this switch",
        ),
        (
            RULES,
            "Any -> gravel",
            "'gravel' is not a case of this switch",
        ),
        (RULES, "grass -> stone, marker=", "destination_marker"),
        (RULES, "grass -> stone, bridge=", "bridge"),
        (CASES, "", "cases"),
        (CASES, "gravel = x", "gravel"),
        (CASES, "grass = a\ngrass = b", "must be nonempty and unique"),
        (CASES, "grass =", "event"),
        (PARAMETER, "weather", "weather"),
        (PARAMETER, "", "parameter"),
        (CHILD_PARAMETERS, "weight", "is not <parameter>=<value>"),
        (CHILD_PARAMETERS, "weight=loud", "is not a number"),
        (RULES, "grass", "is not <from> -> <to>"),
    ];
    for (id, text, part) in cases {
        let mut event: AudioEventDefinition = toml::from_str(MATRIX).unwrap();
        let refused = apply_edits(&mut event, &text_of(id, text), |_| Ok(())).unwrap_err();
        assert!(refused.is_error(), "{id} {text}");
        assert!(refused.to_string().contains(part), "{id} {text}: {refused}");
    }
}

#[test]
fn a_change_across_fields_waits_until_it_holds_together() {
    let with_weather = MATRIX.replace(
        "[instrument]\n",
        "[[parameters]]\nname = \"weather\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"sun\", \"rain\"]\ndefault = 0\n\n[instrument]\n",
    );
    let mut event: AudioEventDefinition = toml::from_str(&with_weather).unwrap();
    // Alone, the new parameter's labels answer none of the cases.
    let mut pending = text_of(PARAMETER, "weather");
    assert!(apply_edits(&mut event.clone(), &pending, |_| Ok(())).is_err());
    pending.insert(CASES.to_owned(), format!("sun = {GRASS}\nrain = {STONE}"));
    let refused = pending.clone();
    apply_edits(&mut event, &refused, |_| Ok(())).unwrap();
    assert_eq!(switch_of(&event).parameter, "weather");
    assert_eq!(switch_of(&event).cases[1].label, "rain");
}

#[test]
fn a_renamed_label_follows_into_its_cases_and_every_rule() {
    let rows = "grass -> stone, sync=next_bar\nAny -> grass\ngrass -> Any\nstone -> water";
    let saved = authored(&typed(&text_of(RULES, rows)), |event| {
        rename_label(event, "grass", "Wet, slick grass").unwrap();
    });
    let reopened = parse(&saved);
    let switch = switch_of(&reopened);
    let ParameterKind::Labeled { labels, .. } = &reopened.parameters[0].kind else {
        panic!("a labeled parameter");
    };
    assert_eq!(labels[0], "Wet, slick grass");
    assert_eq!(switch.cases[0].label, "Wet, slick grass");
    assert_eq!(switch.cases[0].event, GRASS);
    assert_eq!(
        rules_text(&switch.rules),
        "\"Wet, slick grass\" -> stone, sync=next_bar\nAny -> \"Wet, slick grass\"\n\"Wet, slick grass\" -> Any\nstone -> water"
    );
    assert!(saved.contains("trigger = \"hit\""), "{saved}");

    // What a rename would make ambiguous is refused, and nothing moves.
    for (old, new) in [("stone", "water"), ("stone", ""), ("gravel", "slate")] {
        let mut event = reopened.clone();
        assert!(rename_label(&mut event, old, new).is_err(), "{old} {new}");
        assert_eq!(event, reopened);
    }
    // A parameter that is gone has no labels to rename.
    let mut lost = reopened.clone();
    lost.parameters.clear();
    assert!(rename_label(&mut lost, "stone", "slate").is_err());
    // Another instrument is no switch.
    let mut single: AudioEventDefinition = toml::from_str(&event_playing("clip")).unwrap();
    assert!(rename_label(&mut single, "stone", "slate").is_err());
}

#[test]
fn a_new_spelling_of_the_parameter_carries_the_cases_and_rules_over_it() {
    let kind = |labels: &[&str]| ParameterKind::Labeled {
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        default: 0,
    };
    let rules = parse_rules("grass -> stone\nAny -> grass\nstone -> Any\nwater -> grass").unwrap();
    let switch = surfaces(rules);
    let old = kind(&["grass", "stone", "water"]);

    let mut renamed = switch.clone();
    relabel_cases(&mut renamed, &old, &kind(&["moss", "stone", "water"]));
    assert_eq!(renamed.cases[0].label, "moss");
    assert_eq!(renamed.cases[0].event, "grass.event");
    assert_eq!(
        rules_text(&renamed.rules),
        "moss -> stone\nAny -> moss\nstone -> Any\nwater -> moss"
    );

    // Two labels trading names trade their cases and rules too.
    let mut swapped = switch.clone();
    relabel_cases(&mut swapped, &old, &kind(&["stone", "grass", "water"]));
    assert_eq!(swapped.cases[0].label, "stone");
    assert_eq!(swapped.cases[1].label, "grass");
    assert_eq!(
        rules_text(&swapped.rules),
        "stone -> grass\nAny -> stone\ngrass -> Any\nwater -> stone"
    );

    // A list of another length moves nothing, nor does another kind of parameter.
    let mut shorter = switch.clone();
    relabel_cases(&mut shorter, &old, &kind(&["stone"]));
    assert_eq!(shorter, switch);
    let continuous = ParameterKind::Continuous {
        min: 0.0,
        max: 1.0,
        default: 0.0,
    };
    let mut other = switch.clone();
    relabel_cases(&mut other, &old, &continuous);
    assert_eq!(other, switch);
}

#[test]
fn a_new_music_switch_starts_on_a_labeled_parameter_and_says_what_it_lacks() {
    let single = event_playing("clip").replace(
        "[instrument]\n",
        "[[parameters]]\nname = \"speed\"\n\n[parameters.kind]\ntype = \"continuous\"\nmin = 0.0\nmax = 1.0\ndefault = 0.0\n\n[[parameters]]\nname = \"surface\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"grass\", \"stone\"]\ndefault = 0\n\n[instrument]\n",
    );
    let mut event = parse(&single);
    make(&mut event).unwrap();
    let switch = switch_of(&event);
    assert_eq!(switch.parameter, "surface");
    assert!(switch.cases.is_empty());
    assert!(event.validate().is_err(), "the save waits for its cases");
    let mut cased = event.clone();
    apply_text(
        &mut cased,
        CASES,
        &format!("grass = {GRASS}\nstone = {STONE}"),
    )
    .unwrap();
    cased.validate().unwrap();
    let saved = authored(&single, |stored| *stored = cased);
    assert!(saved.starts_with("# Authored by hand.\n"), "{saved}");
    assert!(saved.contains("type = \"music_switch\""), "{saved}");

    // A switch brings its table, and only a music switch has rules to give up.
    let table = MATRIX
        .replace("type = \"music_switch\"", "type = \"switch\"")
        .replace(
            "\n[[instrument.stingers.entries]]\ntrigger = \"hit\"\nevent = \"project://assets/audio/underwater.acaciadata\"\ndont_repeat_seconds = 0.5\n\n[instrument.stingers.entries.sync]\ntype = \"next_beat\"\n",
            "",
        );
    let mut switched = parse(&table);
    make(&mut switched).unwrap();
    switched.validate().unwrap();
    assert_eq!(switch_of(&switched).cases.len(), 3);
    assert!(switch_of(&switched).child.inherit_bus);

    // A timeline, or what only voices carry, stays until a person clears it.
    let mut timed = parse(&single);
    timed.timeline.cues = Some(acacia_audio_device::event::tempo::SegmentCues {
        entry_seconds: 0.5,
        exit_seconds: None,
    });
    let before = timed.clone();
    let refused = make(&mut timed).unwrap_err();
    assert!(refused.to_string().contains("holds no voices"), "{refused}");
    assert_eq!(timed, before);

    // What this panel cannot model is left for the source to change.
    for instrument in every_instrument() {
        let mut other = parse(&single);
        other.instrument = instrument;
        let kept = other.clone();
        let kind = crate::event::instrument_kind(&kept.instrument);
        match make(&mut other) {
            Ok(()) => assert!(
                matches!(other.instrument, Instrument::MusicSwitch(_)),
                "{kind}"
            ),
            Err(refused) => {
                assert!(
                    refused.to_string().contains("Source panel"),
                    "{kind}: {refused}"
                );
                assert_eq!(other, kept, "{kind}");
            }
        }
    }
}
