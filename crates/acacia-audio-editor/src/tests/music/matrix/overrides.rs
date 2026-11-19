//! What a music switch sets on the events it starts, held to the runtime's rule.

use acacia_audio::{AudioEventDefinition, ParameterDefinition, ParameterFlags, ParameterKind};

use super::super::super::matrix::overrides::refused_overrides;
use super::{event_playing, named, parse, rule, surfaces};

const STARTED: [&str; 5] = [
    "grass.event",
    "stone.event",
    "water.event",
    "default.event",
    "bridge.event",
];

fn weight(flags: ParameterFlags) -> ParameterDefinition {
    ParameterDefinition {
        name: "weight".to_owned(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        flags,
    }
}

fn segment(parameters: Vec<ParameterDefinition>) -> AudioEventDefinition {
    let mut event = parse(&event_playing("clip.wav"));
    event.parameters = parameters;
    event
}

/// A switch setting `weight` on its cases, its default and one rule's bridge.
fn refusals(load: impl Fn(&str) -> Option<AudioEventDefinition>) -> Vec<String> {
    let mut bridged = rule(named("grass"), named("stone"));
    bridged.bridge = Some("bridge.event".to_owned());
    let mut switch = surfaces(vec![bridged]);
    switch.child.parameters = [("weight".to_owned(), 0.5)].into();
    refused_overrides(&switch, &load)
}

#[test]
fn every_event_the_switch_starts_must_take_what_it_sets() {
    let taking = || segment(vec![weight(ParameterFlags::empty())]);
    assert!(refusals(|_| Some(taking())).is_empty());

    for lacking in STARTED {
        let refused = refusals(|reference| {
            Some(if reference == lacking {
                segment(Vec::new())
            } else {
                taking()
            })
        });
        assert_eq!(refused.len(), 1, "{lacking}: {refused:?}");
        assert!(refused[0].starts_with(lacking), "{}", refused[0]);
        assert!(refused[0].contains("'weight'"), "{}", refused[0]);
        assert!(
            refused[0].contains("unknown event parameter override"),
            "{}",
            refused[0]
        );
    }
}

#[test]
fn an_override_answers_to_every_refusal_of_the_runtime() {
    for (flags, reason) in [
        (ParameterFlags::GLOBAL, "must be local"),
        (ParameterFlags::OWNER, "must be local"),
        (ParameterFlags::READ_ONLY, "read-only"),
    ] {
        let refused = refusals(|_| Some(segment(vec![weight(flags)])));
        assert_eq!(refused.len(), STARTED.len(), "{refused:?}");
        assert!(refused[0].contains(reason), "{}", refused[0]);
    }
}

#[test]
fn a_reference_that_names_no_event_is_left_to_the_reference_checks() {
    assert!(refusals(|_| None).is_empty());
}
