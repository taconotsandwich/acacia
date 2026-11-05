use acacia_audio::event::{DIALOGUE_WILDCARD as WILD, DialogueEntry, DialogueEvent};
use acacia_audio::{
    AudioEventDefinition, Instrument, ParameterDefinition, ParameterFlags, ParameterKind,
};

use super::resolver::{Pick, rehearse};
use super::{
    ARGUMENTS, ENTRIES, FALLBACK, NOT_DIALOGUE, edited, format_arguments, format_entries,
    format_tree, line_problem, parse_arguments, parse_entries, set_arguments, summary, test_labels,
};
use crate::event::event_template;

const SEED: u64 = 0x5eed_1234_abcd;

fn labeled(name: &str, labels: &[&str]) -> ParameterDefinition {
    ParameterDefinition {
        name: name.to_owned(),
        kind: ParameterKind::Labeled {
            labels: labels.iter().map(|label| (*label).to_owned()).collect(),
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

fn entry(path: &[&str], event: &str) -> DialogueEntry {
    weighted(path, event, 1.0)
}

fn weighted(path: &[&str], event: &str, weight: f32) -> DialogueEntry {
    DialogueEntry {
        path: path.iter().map(|label| (*label).to_owned()).collect(),
        event: event.to_owned(),
        weight,
    }
}

fn programmer() -> AudioEventDefinition {
    toml::from_str(&event_template("dialogue")).unwrap()
}

fn event(
    parameters: Vec<ParameterDefinition>,
    entries: Vec<DialogueEntry>,
    fallback: Option<&str>,
) -> AudioEventDefinition {
    let mut event = programmer();
    let arguments = parameters
        .iter()
        .map(|parameter| parameter.name.clone())
        .collect();
    event.parameters = parameters;
    event.instrument = Instrument::Dialogue(DialogueEvent {
        arguments,
        entries,
        fallback: fallback.map(str::to_owned),
        child: Default::default(),
    });
    event
}

fn speaking(entries: Vec<DialogueEntry>, fallback: Option<&str>) -> AudioEventDefinition {
    event(
        vec![
            labeled("speaker", &["hero", "villain"]),
            labeled("mood", &["calm", "angry"]),
        ],
        entries,
        fallback,
    )
}

fn dialogue(event: &AudioEventDefinition) -> &DialogueEvent {
    match &event.instrument {
        Instrument::Dialogue(dialogue) => dialogue,
        other => panic!("{other:?} is not dialogue"),
    }
}

fn picks(event: &AudioEventDefinition, labels: &[&str], seed: u64, starts: usize) -> Vec<Pick> {
    let labels: Vec<String> = labels.iter().map(|label| (*label).to_owned()).collect();
    rehearse(event, dialogue(event), &labels, seed, starts).unwrap()
}

fn one_pick(event: &AudioEventDefinition, labels: &[&str]) -> Pick {
    picks(event, labels, SEED, 1).remove(0)
}

#[test]
fn the_engine_plays_the_most_specific_entry_whatever_the_list_order() {
    let tree = || {
        vec![
            entry(&[WILD, WILD], "any_any"),
            entry(&["hero", WILD], "hero_any"),
            entry(&[WILD, "calm"], "any_calm"),
            entry(&["hero", "calm"], "hero_calm"),
        ]
    };
    let cases = [
        (["hero", "calm"], "hero_calm"),
        (["hero", "angry"], "hero_any"),
        (["villain", "calm"], "any_calm"),
        (["villain", "angry"], "any_any"),
    ];
    for reversed in [false, true] {
        let mut entries = tree();
        if reversed {
            entries.reverse();
        }
        let event = speaking(entries, Some("fallback"));
        for (labels, expected) in cases {
            assert_eq!(one_pick(&event, &labels), Ok(expected.to_owned()));
        }
    }
}

#[test]
fn the_engine_orders_wildcards_by_how_many_and_then_by_the_earlier_argument() {
    let cases: [(&[&[&str]], &[&str]); 5] = [
        (&[&["x", WILD, WILD], &[WILD, "y", "z"]], &[WILD, "y", "z"]),
        (
            &[&[WILD, "y", WILD], &["x", WILD, WILD]],
            &["x", WILD, WILD],
        ),
        (
            &[&[WILD, WILD, "z"], &[WILD, "y", WILD]],
            &[WILD, "y", WILD],
        ),
        (&[&["x", WILD, "z"], &["x", "y", WILD]], &["x", "y", WILD]),
        (
            &[&["w", "y", "z"], &[WILD, WILD, WILD]],
            &[WILD, WILD, WILD],
        ),
    ];
    let three = |paths: &[&[&str]]| {
        let entries = paths
            .iter()
            .map(|path| entry(path, &path.join("/")))
            .collect();
        event(
            vec![
                labeled("a", &["x", "w"]),
                labeled("b", &["y", "w"]),
                labeled("c", &["z"]),
            ],
            entries,
            None,
        )
    };
    for (paths, expected) in cases {
        let expected = Ok(expected.join("/"));
        assert_eq!(one_pick(&three(paths), &["x", "y", "z"]), expected);
        let reversed: Vec<&[&str]> = paths.iter().rev().copied().collect();
        assert_eq!(one_pick(&three(&reversed), &["x", "y", "z"]), expected);
    }
    let none = one_pick(
        &three(&[&["w", WILD, WILD], &[WILD, "w", WILD]]),
        &["x", "y", "z"],
    );
    assert!(none.unwrap_err().contains("no entry matches"));
}

#[test]
fn weights_choose_among_equal_matches_and_the_seed_fixes_the_order() {
    let event = speaking(
        vec![
            weighted(&["hero", "calm"], "hero_calm", 3.0),
            weighted(&["hero", "calm"], "hero_any", 1.0),
            entry(&[WILD, WILD], "any_any"),
        ],
        None,
    );
    let labels = ["hero", "calm"];
    let first = picks(&event, &labels, SEED, 400);
    assert_eq!(first, picks(&event, &labels, SEED, 400));
    assert_ne!(first, picks(&event, &labels, SEED + 0x1357_9bdf, 400));
    let count = |line: &str| {
        first
            .iter()
            .filter(|pick| **pick == Ok(line.into()))
            .count()
    };
    let (heavy, light) = (count("hero_calm"), count("hero_any"));
    assert_eq!(heavy + light, 400, "only the most specific entries play");
    assert!((260..=340).contains(&heavy), "{heavy} of 400 at weight 3:1");
}

#[test]
fn a_lone_match_plays_and_the_fallback_plays_when_nothing_matches_under_every_seed() {
    let lone = speaking(vec![entry(&["hero", WILD], "hero_any")], Some("fallback"));
    assert_eq!(
        one_pick(&lone, &["hero", "angry"]),
        Ok("hero_any".to_owned())
    );
    assert_eq!(
        one_pick(&lone, &["villain", "angry"]),
        Ok("fallback (fallback)".to_owned())
    );
    let event = speaking(
        vec![
            entry(&["hero", "calm"], "hero_calm"),
            entry(&["hero", "calm"], "hero_any"),
        ],
        Some("fallback"),
    );
    for seed in [SEED, SEED + 1, SEED + 2] {
        assert_eq!(
            picks(&event, &["villain", "calm"], seed, 1),
            vec![Ok("fallback (fallback)".to_owned())]
        );
    }
}

#[test]
fn no_match_and_no_fallback_reports_what_the_engine_reports() {
    let event = speaking(vec![entry(&["hero", WILD], "hero_any")], None);
    let silent = picks(&event, &["villain", "calm"], SEED, 2);
    for pick in &silent {
        assert!(pick.as_ref().unwrap_err().contains("no entry matches"));
    }
}

#[test]
fn the_test_reads_its_labels_and_seed_and_counts_what_played() {
    let event = speaking(
        vec![
            weighted(&["hero", "calm"], "heavy", 3.0),
            weighted(&["hero", "calm"], "light", 1.0),
        ],
        Some("fallback"),
    );
    let result = test_labels(&event, "hero, calm", "7").unwrap();
    let lines: Vec<&str> = result.lines().collect();
    assert_eq!(lines.len(), 2, "{result}");
    assert!(lines[0].starts_with("heavy: "), "{result}");
    assert!(lines[1].starts_with("light: "), "{result}");
    assert!(lines[0].ends_with(" of 400"), "{result}");
    assert_eq!(result, test_labels(&event, "hero, calm", " 7 ").unwrap());
    assert_eq!(
        test_labels(&event, "villain, calm", "").unwrap(),
        "fallback (fallback): 400 of 400"
    );

    let refused = |labels, seed| test_labels(&event, labels, seed).unwrap_err();
    assert!(refused("hero", "").contains("speaker, mood"));
    assert!(refused("hero, calm", "soon").contains("'soon' is not a seed"));
    assert!(refused("nobody, calm", "").contains("nobody"));
    assert_eq!(
        test_labels(&programmer(), "hero", "").unwrap_err(),
        NOT_DIALOGUE
    );
    assert_eq!(
        summary(&[
            Ok("b".to_owned()),
            Err("a".to_owned()),
            Ok("b".to_owned()),
            Ok("c".to_owned())
        ]),
        "b: 2 of 4\na: 1 of 4\nc: 1 of 4"
    );
}

#[test]
fn fields_read_back_as_they_are_shown() {
    let event = speaking(
        vec![
            weighted(&["hero", WILD], "project://assets/a.wav", 2.5),
            entry(&[WILD, "calm"], "project://assets/b.wav"),
        ],
        None,
    );
    let shown = format_entries(&dialogue(&event).entries);
    assert_eq!(
        shown,
        "hero, * = project://assets/a.wav @ 2.5\n*, calm = project://assets/b.wav"
    );
    assert_eq!(parse_entries(&shown).unwrap(), dialogue(&event).entries);
    assert_eq!(
        format_arguments(&event.parameters, dialogue(&event)),
        "speaker: hero, villain\nmood: calm, angry"
    );
    assert_eq!(
        parse_arguments(" speaker: hero, villain \n\n mood : calm ").unwrap(),
        vec![
            (
                "speaker".to_owned(),
                vec!["hero".to_owned(), "villain".to_owned()]
            ),
            ("mood".to_owned(), vec!["calm".to_owned()]),
        ]
    );
    assert!(parse_entries("hero, calm").unwrap_err().contains("is not"));
    assert!(
        parse_entries("hero = line @ many")
            .unwrap_err()
            .contains("'many' is not a weight")
    );
    assert!(parse_arguments("speaker").unwrap_err().contains("is not"));
}

#[test]
fn entries_follow_their_arguments_when_the_list_changes() {
    let start = || speaking(vec![entry(&["hero", "calm"], "line")], Some("fallback"));
    let with = |text: &str| {
        let mut event = start();
        let mut parameters = std::mem::take(&mut event.parameters);
        let Instrument::Dialogue(dialogue) = &mut event.instrument else {
            unreachable!()
        };
        set_arguments(dialogue, &mut parameters, parse_arguments(text).unwrap()).unwrap();
        event.parameters = parameters;
        event
    };
    let path = |event: &AudioEventDefinition| dialogue(event).entries[0].path.clone();

    // A new argument matches every label, and has its parameter.
    let grown = with("speaker: hero, villain\nmood: calm, angry\nplace: town");
    assert_eq!(path(&grown), ["hero", "calm", WILD]);
    grown.validate().unwrap();

    // A dropped argument takes its column, not its parameter.
    let shrunk = with("mood: calm, angry");
    assert_eq!(path(&shrunk), ["calm"]);
    assert_eq!(shrunk.parameters.len(), 2);
    shrunk.validate().unwrap();

    // Reordered, each column moves with its argument.
    let swapped = with("mood: calm, angry\nspeaker: hero, villain");
    assert_eq!(path(&swapped), ["calm", "hero"]);
    swapped.validate().unwrap();

    // Renamed, the column stays and the parameter takes the name.
    let renamed = with("speaker: hero, villain\ntone: calm, angry");
    assert_eq!(path(&renamed), ["hero", "calm"]);
    assert!(renamed.parameters.iter().all(|p| p.name != "mood"));
    renamed.validate().unwrap();
}

#[test]
fn a_parameter_keeps_its_default_label_while_the_label_stays() {
    let mut event = speaking(vec![], Some("fallback"));
    event.parameters[1].kind = ParameterKind::Labeled {
        labels: vec!["calm".to_owned(), "angry".to_owned()],
        default: 1,
    };
    event.parameters[1].flags = ParameterFlags::HOLD_ON_STOP;
    let default = |event: &AudioEventDefinition| match &event.parameters[1].kind {
        ParameterKind::Labeled { default, .. } => *default,
        other => panic!("{other:?}"),
    };

    let edit = edited(
        &event,
        ARGUMENTS,
        "speaker: hero, villain\nmood: bored, calm, angry",
    )
    .unwrap();
    assert_eq!(default(&edit), 2);
    assert_eq!(edit.parameters[1].flags, ParameterFlags::HOLD_ON_STOP);

    let edit = edited(&event, ARGUMENTS, "speaker: hero, villain\nmood: calm").unwrap();
    assert_eq!(default(&edit), 0);
}

#[test]
fn an_edit_that_could_not_import_is_refused() {
    let event = speaking(vec![entry(&["hero", "calm"], "line")], Some("fallback"));
    let refused = |id, text| edited(&event, id, text).unwrap_err();

    assert!(refused(ENTRIES, "hero = line").contains("one label or wildcard per argument"));
    assert!(refused(ENTRIES, "nobody, calm = line").contains("'nobody' is not a label"));
    assert!(refused(ENTRIES, "hero, calm = line @ 0").contains("finite and positive"));
    assert!(refused(ARGUMENTS, "speaker: villain\nmood: calm").contains("'hero' is not a label"));

    // With no lines left, the fallback has to stay.
    let lone = speaking(vec![], Some("fallback"));
    assert!(
        edited(&lone, FALLBACK, "  ")
            .unwrap_err()
            .contains("an entry or a fallback")
    );
    assert_eq!(
        dialogue(&edited(&event, FALLBACK, "  ").unwrap()).fallback,
        None
    );

    let mut flat = speaking(vec![], Some("fallback"));
    flat.parameters[0].kind = ParameterKind::Continuous {
        min: 0.0,
        max: 1.0,
        default: 0.0,
    };
    assert!(
        edited(&flat, ARGUMENTS, "speaker: hero\nmood: calm")
            .unwrap_err()
            .contains("without labels")
    );
    assert_eq!(
        edited(&programmer(), FALLBACK, "line").unwrap_err(),
        NOT_DIALOGUE
    );
}

#[test]
fn the_tree_branches_by_argument_with_exact_labels_before_the_wildcard() {
    let event = speaking(
        vec![
            entry(&[WILD, WILD], "any_any"),
            entry(&["hero", WILD], "hero_any"),
            weighted(&["hero", "calm"], "hero_calm", 3.0),
            entry(&["hero", "calm"], "hero_calm_too"),
            entry(&[WILD, "calm"], "any_calm"),
        ],
        Some("fallback"),
    );
    assert_eq!(
        format_tree(dialogue(&event)),
        "speaker: hero\n  mood: calm\n    hero_calm (weight 3)\n    hero_calm_too (weight 1)\n  mood: *\n    hero_any (weight 1)\nspeaker: *\n  mood: calm\n    any_calm (weight 1)\n  mood: *\n    any_any (weight 1)\nFallback: fallback"
    );
    assert_eq!(
        format_tree(dialogue(&speaking(
            vec![entry(&["hero", "calm"], "line")],
            None
        ))),
        "speaker: hero\n  mood: calm\n    line (weight 1)\nNo fallback: a start nothing matches plays nothing."
    );
}

#[test]
fn a_line_that_is_no_event_is_named_wherever_it_stands() {
    let no_event = |line: &str| line.ends_with(".wav");
    let line = |entries, fallback: Option<&str>| {
        let event = event(vec![labeled("speaker", &["hero"])], entries, fallback);
        line_problem(dialogue(&event), &no_event)
    };
    let good = "project://assets/good.acaciadata";
    let clip = "project://assets/a.wav";
    assert_eq!(line(vec![entry(&["hero"], good)], Some(good)), None);
    for found in [
        line(vec![entry(&["hero"], clip)], Some(good)),
        line(vec![entry(&["hero"], good)], Some(clip)),
    ] {
        assert!(found.unwrap().contains(clip));
    }
}
