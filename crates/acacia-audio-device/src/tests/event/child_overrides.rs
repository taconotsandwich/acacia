//! What an event sets on the events it starts, held to the rule the runtime
//! starts them by, for every instrument that sets anything on them.

use std::cell::RefCell;

use super::*;
use crate::{
    event::DialogueEntry, event::DialogueEvent, event::MusicPlaylist, event::MusicRuleMatch,
    event::MusicSwitchContainer, event::MusicSync, event::MusicTransitionRule, event::PlaylistItem,
    event::SelectionMode, event::StealingMode, event::Stinger, event::StingerTable,
    event::SwitchCase, event::SwitchContainer, event::Timeline,
};
use acacia_audio_mixer::voice::fade::Fade;
use acacia_audio_mixer::{
    event::parameter::ParameterDefinition, event::parameter::ParameterFlags,
    event::parameter::ParameterKind,
};

fn definition(
    instrument: Instrument,
    parameters: Vec<ParameterDefinition>,
) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "test".into(),
        bus: "Master".into(),
        priority: 128,
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument,
        parameters,
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    }
}

fn weight(flags: ParameterFlags) -> ParameterDefinition {
    ParameterDefinition {
        name: "weight".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        flags,
    }
}

/// An event of its own, with `parameters` for an override to set.
fn segment(parameters: Vec<ParameterDefinition>) -> AudioEventDefinition {
    definition(
        Instrument::Single {
            clip: "clip.wav".into(),
        },
        parameters,
    )
}

fn weighted() -> ChildOptions {
    ChildOptions {
        parameters: [("weight".to_owned(), 0.5)].into(),
        ..Default::default()
    }
}

fn case(label: &str) -> SwitchCase {
    SwitchCase {
        label: label.into(),
        event: format!("{label}.event"),
    }
}

fn stingers() -> StingerTable {
    StingerTable {
        entries: vec![Stinger {
            trigger: "hit".into(),
            event: "stinger.event".into(),
            sync: MusicSync::Immediate,
            dont_repeat_seconds: 0.0,
        }],
    }
}

fn switch() -> Instrument {
    Instrument::Switch(SwitchContainer {
        parameter: "surface".into(),
        cases: vec![case("grass"), case("stone")],
        default_event: Some("default.event".into()),
        crossfade: Fade::NONE,
        child: weighted(),
    })
}

fn playlist() -> Instrument {
    let item = |event: &str| PlaylistItem::Segment {
        event: event.into(),
        loop_count: 1,
        weight: 1.0,
    };
    Instrument::Playlist(MusicPlaylist {
        root: PlaylistItem::Group {
            selection: SelectionMode::Sequential,
            children: vec![
                item("intro.event"),
                PlaylistItem::Group {
                    selection: SelectionMode::Random,
                    children: vec![item("verse.event"), item("intro.event")],
                    loop_count: 1,
                    weight: 1.0,
                },
            ],
            loop_count: 1,
            weight: 1.0,
        },
        stingers: stingers(),
        child: weighted(),
    })
}

fn music_switch() -> Instrument {
    Instrument::MusicSwitch(MusicSwitchContainer {
        parameter: "surface".into(),
        cases: vec![case("grass"), case("stone")],
        default_event: Some("default.event".into()),
        rules: vec![MusicTransitionRule {
            from: MusicRuleMatch::Any,
            to: MusicRuleMatch::Any,
            sync: MusicSync::Immediate,
            fade_out: Fade::NONE,
            fade_in: Fade::NONE,
            bridge: Some("bridge.event".into()),
            destination_marker: None,
        }],
        stingers: stingers(),
        child: weighted(),
    })
}

fn dialogue() -> Instrument {
    Instrument::Dialogue(DialogueEvent {
        arguments: vec!["who".into()],
        entries: vec![DialogueEntry {
            path: vec!["*".into()],
            event: "line.event".into(),
            weight: 1.0,
        }],
        fallback: Some("fallback.event".into()),
        child: weighted(),
    })
}

fn nested() -> Instrument {
    Instrument::Nested {
        event: "child.event".into(),
        parameters: [("weight".to_owned(), 0.5)].into(),
        inherit_parameters: false,
        inherit_bus: false,
    }
}

/// Every instrument that sets overrides, the field that holds them, and every
/// event it starts with them.
fn starters() -> [(Instrument, &'static str, &'static [&'static str]); 5] {
    [
        (
            switch(),
            "instrument.child.parameters",
            &["grass.event", "stone.event", "default.event"],
        ),
        (
            playlist(),
            "instrument.child.parameters",
            &["intro.event", "verse.event"],
        ),
        (
            music_switch(),
            "instrument.child.parameters",
            &[
                "grass.event",
                "stone.event",
                "default.event",
                "bridge.event",
            ],
        ),
        (
            dialogue(),
            "instrument.child.parameters",
            &["line.event", "fallback.event"],
        ),
        (nested(), "instrument.parameters", &["child.event"]),
    ]
}

#[test]
fn every_event_an_instrument_starts_must_take_what_it_sets() {
    let taking = || segment(vec![weight(ParameterFlags::empty())]);
    for (instrument, field, started) in starters() {
        let event = definition(instrument, Vec::new());
        event.validate_child_overrides(|_| Some(taking())).unwrap();

        for lacking in started {
            let refusal = event
                .validate_child_overrides(|reference| {
                    Some(if reference == *lacking {
                        segment(Vec::new())
                    } else {
                        taking()
                    })
                })
                .unwrap_err()
                .to_string();
            let runtime = segment(Vec::new())
                .validate_override("weight", 0.5)
                .unwrap_err();
            assert!(
                refusal.contains(&format!(
                    "{field}: {lacking} cannot take the override 'weight'"
                )),
                "{refusal}"
            );
            assert!(refusal.ends_with(&runtime.to_string()), "{refusal}");
        }
    }
}

#[test]
fn an_override_answers_to_every_refusal_of_the_runtime() {
    for (flags, reason) in [
        (ParameterFlags::GLOBAL, "must be local"),
        (ParameterFlags::OWNER, "must be local"),
        (ParameterFlags::READ_ONLY, "read-only"),
    ] {
        for (instrument, _, _) in starters() {
            let refusal = definition(instrument, Vec::new())
                .validate_child_overrides(|_| Some(segment(vec![weight(flags)])))
                .unwrap_err();
            assert!(refusal.to_string().contains(reason), "{refusal}");
        }
    }
}

#[test]
fn a_stinger_starts_with_no_overrides_and_is_not_held_to_them() {
    for instrument in [playlist(), music_switch()] {
        definition(instrument, Vec::new())
            .validate_child_overrides(|reference| {
                Some(if reference == "stinger.event" {
                    segment(Vec::new())
                } else {
                    segment(vec![weight(ParameterFlags::empty())])
                })
            })
            .unwrap();
    }
}

#[test]
fn a_reference_that_names_no_event_is_left_to_the_reference_checks() {
    for (instrument, _, _) in starters() {
        definition(instrument, Vec::new())
            .validate_child_overrides(|_| None)
            .unwrap();
    }
}

#[test]
fn each_event_is_looked_up_once_and_only_when_something_is_set() {
    let looked_up = RefCell::new(Vec::new());
    let load = |reference: &str| {
        looked_up.borrow_mut().push(reference.to_owned());
        Some(segment(vec![weight(ParameterFlags::empty())]))
    };
    definition(playlist(), Vec::new())
        .validate_child_overrides(load)
        .unwrap();
    assert_eq!(*looked_up.borrow(), ["intro.event", "verse.event"]);

    looked_up.borrow_mut().clear();
    let mut unset = definition(playlist(), Vec::new());
    let Instrument::Playlist(playlist) = &mut unset.instrument else {
        unreachable!("a playlist")
    };
    playlist.child.parameters.clear();
    unset.validate_child_overrides(load).unwrap();
    assert!(looked_up.borrow().is_empty());

    let single = segment(Vec::new());
    single.validate_child_overrides(load).unwrap();
    assert!(looked_up.borrow().is_empty());
}
