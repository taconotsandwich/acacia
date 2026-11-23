//! The switch container's case table, through the merge a document stage makes.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_audio::{Fade, FadeShape, Instrument, ParameterKind};
use acacia_audio_device::{
    event::child_options::ChildOptions, event::switch::SwitchCase, event::switch::SwitchContainer,
};

use super::super::instrument_edit::{KIND_SWITCH, apply_click as kind_click, instrument_kind};
use super::super::switch::*;
use super::{Runtime, SEED, authored, parse};

const SWITCHED: &str = "# Hand-kept.\ntype = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 8\nstealing = \"oldest\"\n\n[[parameters]]\nname = \"surface\"\n\n[parameters.kind]\ntype = \"labeled\"\nlabels = [\"Wet, slick grass\", \"Stone\", \"Sand\"]\ndefault = 1\n\n[instrument]\ntype = \"switch\"\nparameter = \"surface\"\n\n[[instrument.cases]]\nlabel = \"Wet, slick grass\"\nevent = \"grass\"\n\n[[instrument.cases]]\nlabel = \"Stone\"\nevent = \"stone\"\n";

fn switch_of(text: &str) -> SwitchContainer {
    match parse(text).instrument {
        Instrument::Switch(switch) => switch,
        other => panic!("{other:?} is no switch"),
    }
}

fn labels_of(text: &str) -> Vec<String> {
    let event = parse(text);
    match &event.parameters[0].kind {
        acacia_audio::ParameterKind::Labeled { labels, .. } => labels.clone(),
        other => panic!("{other:?} has no labels"),
    }
}

#[test]
fn the_case_table_round_trips_with_what_a_switch_holds() {
    let text = authored(SWITCHED, |event| {
        apply_text(
            event,
            CASES,
            "Wet, slick grass = grass\nStone = stone\n\nSand = sand\n",
        )
        .unwrap();
        apply_text(event, DEFAULT, " stone ").unwrap();
        apply_text(event, CROSSFADE, "0.5 s_curve").unwrap();
        apply_text(event, CHILD_PARAMETERS, "gain=0.5").unwrap();
        apply_click(event, CHILD_INHERIT_BUS).unwrap();
    });
    assert!(text.starts_with("# Hand-kept.\n"), "{text}");
    parse(&text).validate().unwrap();
    assert_eq!(
        switch_of(&text),
        SwitchContainer {
            parameter: "surface".to_owned(),
            cases: vec![
                SwitchCase {
                    label: "Wet, slick grass".to_owned(),
                    event: "grass".to_owned(),
                },
                SwitchCase {
                    label: "Stone".to_owned(),
                    event: "stone".to_owned(),
                },
                SwitchCase {
                    label: "Sand".to_owned(),
                    event: "sand".to_owned(),
                },
            ],
            default_event: Some("stone".to_owned()),
            crossfade: Fade {
                seconds: 0.5,
                shape: FadeShape::SCurve,
            },
            child: ChildOptions {
                parameters: BTreeMap::from([("gain".to_owned(), 0.5)]),
                inherit_parameters: false,
                inherit_bus: true,
            },
        }
    );

    let cleared = authored(&text, |event| {
        apply_text(event, DEFAULT, "").unwrap();
        apply_text(event, CHILD_PARAMETERS, "").unwrap();
        apply_click(event, CHILD_INHERIT_BUS).unwrap();
    });
    assert!(!cleared.contains("default_event"), "{cleared}");
    assert!(!cleared.contains("child"), "{cleared}");
}

#[test]
fn a_row_that_does_not_read_leaves_the_table_alone() {
    let mut event = parse(SWITCHED);
    let before = event.clone();
    let refusal = apply_text(&mut event, CASES, "Stone stone").unwrap_err();
    assert!(refusal.message.contains("<label> = <event>"), "{refusal:?}");
    assert_eq!(event, before);
}

#[test]
fn renaming_a_label_renames_the_case_that_answers_it() {
    let text = authored(SWITCHED, |event| {
        rename_label(event, "Stone", "Slate").unwrap();
    });
    assert!(text.starts_with("# Hand-kept.\n"), "{text}");
    parse(&text).validate().unwrap();
    assert_eq!(labels_of(&text), ["Wet, slick grass", "Slate", "Sand"]);
    let switch = switch_of(&text);
    assert_eq!(switch.cases[0].label, "Wet, slick grass");
    assert_eq!(switch.cases[1].label, "Slate");
    assert_eq!(switch.cases[1].event, "stone");

    // A label no case answers renames too.
    let uncased = authored(SWITCHED, |event| {
        rename_label(event, "Sand", "Silt").unwrap();
    });
    assert_eq!(labels_of(&uncased), ["Wet, slick grass", "Stone", "Silt"]);
    assert_eq!(switch_of(&uncased), switch_of(SWITCHED));
}

#[test]
fn renaming_only_a_parameter_label_leaves_what_the_runtime_refuses() {
    // This is why the rename takes both: alone, the case answers nothing.
    let mut event = parse(SWITCHED);
    if let acacia_audio::ParameterKind::Labeled { labels, .. } = &mut event.parameters[0].kind {
        "Slate".clone_into(&mut labels[1]);
    }
    let reason = event.validate().unwrap_err().to_string();
    assert!(reason.contains("is not a label of"), "{reason}");
}

#[test]
fn a_rename_that_could_not_stand_changes_nothing() {
    let mut event = parse(SWITCHED);
    let before = event.clone();
    for (old, new) in [("Gravel", "Slate"), ("Stone", "Sand"), ("Stone", "")] {
        assert!(
            rename_label(&mut event, old, new).is_err(),
            "{old} to {new}"
        );
        assert_eq!(event, before);
    }
    let mut unswitched = parse(super::EVENT);
    assert!(rename_label(&mut unswitched, "Stone", "Slate").is_err());
    assert!(apply_text(&mut unswitched, CASES, "a = b").is_err());
}

#[test]
fn the_labels_without_a_case_are_named() {
    let event = parse(SWITCHED);
    assert_eq!(uncased_labels(&event), ["Sand"]);
    let answered = parse(&authored(SWITCHED, |event| {
        apply_text(event, CASES, "Wet, slick grass = g\nStone = s\nSand = d").unwrap();
    }));
    assert_eq!(uncased_labels(&answered), Vec::<String>::new());
}

#[test]
fn the_instrument_panel_makes_a_switch_on_the_first_labeled_parameter() {
    let mut event = parse(SWITCHED);
    event.instrument = Instrument::Single {
        clip: "one".to_owned(),
    };
    kind_click(&mut event, KIND_SWITCH).unwrap();
    assert_eq!(instrument_kind(&event.instrument), "switch");
    let Instrument::Switch(switch) = &event.instrument else {
        unreachable!();
    };
    assert_eq!(switch.parameter, "surface");
    assert!(event.validate().is_err(), "a switch needs a case to save");
}

#[test]
fn the_runtime_plays_the_case_a_saved_table_names() {
    let mut runtime = Runtime::new(SEED);
    runtime.clip("stone-clip", 4);
    let child = parse(&super::EVENT.replace("\"one\"", "\"stone-clip\""));
    runtime.event("stone", child);
    let text = authored(SWITCHED, |event| {
        rename_label(event, "Stone", "Slate").unwrap();
    });
    let definition = Arc::new(parse(&text));
    runtime.start(&definition);
    for _ in 0..4 {
        runtime.tick();
    }
    assert_eq!(runtime.voices().len(), 1, "the default label's case plays");
}

#[test]
fn a_new_spelling_of_the_labels_carries_the_cases_with_it() {
    let event = parse(SWITCHED);
    let Instrument::Switch(switch) = &event.instrument else {
        panic!("the fixture is a switch");
    };
    let kind = |labels: &[&str]| ParameterKind::Labeled {
        labels: labels.iter().map(ToString::to_string).collect(),
        default: 0,
    };
    let old = kind(&["Wet, slick grass", "Stone", "Sand"]);

    let mut renamed = switch.clone();
    relabel_cases(
        &mut renamed,
        &old,
        &kind(&["Wet, slick grass", "Slate", "Sand"]),
    );
    assert_eq!(renamed.cases[0].label, "Wet, slick grass");
    assert_eq!(renamed.cases[1].label, "Slate");
    assert_eq!(renamed.cases[1].event, "stone");

    // Two labels trading names trade their cases too.
    let mut swapped = switch.clone();
    relabel_cases(
        &mut swapped,
        &old,
        &kind(&["Stone", "Wet, slick grass", "Sand"]),
    );
    assert_eq!(swapped.cases[0].label, "Stone");
    assert_eq!(swapped.cases[1].label, "Wet, slick grass");

    // A list of another length moves nothing.
    let mut shorter = switch.clone();
    relabel_cases(&mut shorter, &old, &kind(&["Stone"]));
    assert_eq!(shorter, *switch);
}
