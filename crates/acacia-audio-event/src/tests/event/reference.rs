//! What an event starts when it plays, whether that comes back to it or nests
//! deeper than the runtime plays, and whether what a stinger or dialogue line
//! names is an event, held to the documents it names.

use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::event::reference::MAX_EVENT_NESTING;
use std::collections::HashMap;

use super::*;
use acacia_audio_device::{
    EventLayer, SelectionMode, StealingMode, Timeline, TimelineAction,
    event::child_options::ChildOptions, event::dialogue::DialogueEntry,
    event::dialogue::DialogueEvent, event::playlist::MusicPlaylist, event::playlist::PlaylistItem,
    event::stinger::MusicSync, event::stinger::Stinger, event::stinger::StingerTable,
    event::switch::SwitchCase, event::switch::SwitchContainer,
};
use acacia_audio_mixer::voice::fade::Fade;

fn definition(instrument: Instrument) -> AudioEventDefinition {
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
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    }
}

fn single() -> AudioEventDefinition {
    definition(Instrument::Single { clip: "one".into() })
}

fn nested(reference: &str) -> AudioEventDefinition {
    definition(Instrument::Nested {
        event: reference.into(),
        parameters: BTreeMap::new(),
        inherit_parameters: false,
        inherit_bus: false,
    })
}

fn start(event: &str) -> EventCommand {
    EventCommand::StartEvent {
        event: event.into(),
        parameters: BTreeMap::new(),
    }
}

/// What the rule says of `event`, the document `own`, in a project that also
/// holds `project`.
fn nesting(
    own: &str,
    event: &AudioEventDefinition,
    project: &[(&str, AudioEventDefinition)],
) -> Result<(), String> {
    let mut documents: HashMap<&str, &AudioEventDefinition> =
        project.iter().map(|(path, event)| (*path, event)).collect();
    documents.insert(own, event);
    event
        .validate_nesting(own, |reference| {
            let event = documents.get(reference)?;
            Some((reference.to_owned(), AudioEventDefinition::clone(event)))
        })
        .map_err(|error| error.to_string())
}

#[test]
fn an_event_that_nests_itself_is_refused_in_the_runtime_s_words() {
    let error = nesting("a", &nested("a"), &[]).unwrap_err();
    assert!(
        error.ends_with(
            "instrument: event reference cycle or depth greater than sixteen: a starts a"
        ),
        "{error}"
    );
}

#[test]
fn an_event_that_comes_back_through_another_names_the_way_round() {
    let error = nesting("a", &nested("b"), &[("b", nested("a"))]).unwrap_err();
    assert!(error.ends_with(": a starts b starts a"), "{error}");
    let error = nesting("c", &nested("a"), &[("a", nested("b")), ("b", nested("a"))]).unwrap_err();
    assert!(error.ends_with(": c starts a starts b starts a"), "{error}");
}

#[test]
fn every_way_of_starting_an_event_counts_toward_a_cycle() {
    let layered = definition(Instrument::Layered {
        layers: vec![EventLayer {
            event: Some("a".into()),
            ..EventLayer::default()
        }],
    });
    let multi = definition(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: vec!["a".into()],
        sequence: None,
    });
    let command = definition(Instrument::Command {
        command: start("a"),
    });
    let switch = |cases: Vec<SwitchCase>, default_event: Option<String>| {
        definition(Instrument::Switch(SwitchContainer {
            parameter: "surface".into(),
            cases,
            default_event,
            crossfade: Fade::NONE,
            child: ChildOptions::default(),
        }))
    };
    let case = switch(
        vec![SwitchCase {
            label: "grass".into(),
            event: "a".into(),
        }],
        None,
    );
    let default = switch(Vec::new(), Some("a".into()));
    let mut acted = single();
    acted.timeline.actions.push(TimelineAction {
        position_seconds: 1.0,
        command: start("a"),
    });
    for event in [nested("a"), layered, multi, command, case, default, acted] {
        let error = nesting("a", &event, &[]).unwrap_err();
        assert!(
            error.contains("event reference cycle"),
            "{:?} starts itself: {error}",
            event.instrument
        );
    }
}

#[test]
fn stopping_or_setting_an_event_starts_nothing() {
    for command in [
        EventCommand::StopEvent {
            event: "a".into(),
            fade: Fade::NONE,
        },
        EventCommand::SetParameter {
            event: "a".into(),
            parameter: "gain".into(),
            value: 1.0,
        },
    ] {
        let as_instrument = definition(Instrument::Command {
            command: command.clone(),
        });
        assert_eq!(as_instrument.started_references(), Vec::<String>::new());
        assert_eq!(nesting("a", &as_instrument, &[]), Ok(()));

        let mut as_action = single();
        as_action.timeline.actions.push(TimelineAction {
            position_seconds: 1.0,
            command,
        });
        assert_eq!(as_action.started_references(), ["one"]);
        assert_eq!(nesting("a", &as_action, &[]), Ok(()));
    }
}

#[test]
fn a_transition_back_to_its_own_event_is_no_cycle() {
    let event: AudioEventDefinition = toml::from_str(
        "name = \"a\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"one\"\n\n[[timeline.transitions]]\nname = \"again\"\n\n[timeline.transitions.destination]\ntype = \"event\"\nevent = \"a\"\n",
    )
    .unwrap();
    assert_eq!(event.asset_references().collect::<Vec<_>>(), ["one", "a"]);
    assert_eq!(event.started_references(), ["one"]);
    assert_eq!(nesting("a", &event, &[]), Ok(()));
}

#[test]
fn an_event_two_others_share_is_no_cycle() {
    let top = definition(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: vec!["b".into(), "c".into()],
        sequence: None,
    });
    let project = [("b", nested("d")), ("c", nested("d")), ("d", single())];
    assert_eq!(nesting("a", &top, &project), Ok(()));
}

#[test]
fn a_reference_the_lookup_does_not_find_starts_nothing_further() {
    assert_eq!(nesting("a", &nested("elsewhere"), &[]), Ok(()));
}

/// `levels` events, each nesting the next, the last with a clip of its own.
fn chain(levels: usize) -> Vec<(String, AudioEventDefinition)> {
    (0..levels)
        .map(|level| {
            let event = if level + 1 == levels {
                single()
            } else {
                nested(&format!("e{}", level + 1))
            };
            (format!("e{level}"), event)
        })
        .collect()
}

fn nests(levels: usize) -> Result<(), String> {
    let events = chain(levels);
    let project = events
        .iter()
        .map(|(path, event)| (path.as_str(), event.clone()))
        .collect::<Vec<_>>();
    nesting("e0", &events[0].1, &project)
}

#[test]
fn sixteen_levels_pass_and_seventeen_are_refused() {
    assert_eq!(MAX_EVENT_NESTING, 16);
    assert_eq!(nests(16), Ok(()));
    let error = nests(17).unwrap_err();
    assert!(
        error.ends_with(
            "instrument: event reference cycle or depth greater than sixteen: e0 nests 17 levels of events"
        ),
        "{error}"
    );
}

fn stingers(event: &str) -> StingerTable {
    StingerTable {
        entries: vec![Stinger {
            trigger: "hit".into(),
            event: event.into(),
            sync: MusicSync::Immediate,
            dont_repeat_seconds: 0.0,
        }],
    }
}

fn dialogue(line: &str, fallback: Option<&str>) -> AudioEventDefinition {
    definition(Instrument::Dialogue(DialogueEvent {
        arguments: vec!["speaker".into()],
        entries: vec![DialogueEntry {
            path: vec!["hero".into()],
            event: line.into(),
            weight: 1.0,
        }],
        fallback: fallback.map(Into::into),
        child: ChildOptions::default(),
    }))
}

/// What the rule says of `event` when only references ending in `.event`
/// name events, and a `.unknown` one names what it cannot tell.
fn targets(event: &AudioEventDefinition) -> Result<(), String> {
    event
        .validate_event_targets(|reference| {
            (!reference.ends_with(".unknown")).then(|| reference.ends_with(".event"))
        })
        .map_err(|error| error.to_string())
}

#[test]
fn a_stinger_that_names_no_event_is_refused_on_the_table_that_holds_it() {
    let mut timed = single();
    timed.timeline.stingers = stingers("step.wav");
    let playlist = definition(Instrument::Playlist(MusicPlaylist {
        root: PlaylistItem::Segment {
            event: "verse.event".into(),
            loop_count: 1,
            weight: 1.0,
        },
        stingers: stingers("muffled.snapshot"),
        child: ChildOptions::default(),
    }));
    for (event, refusal) in [
        (
            timed,
            "timeline.stingers.entries[0].event: 'step.wav' is not an event",
        ),
        (
            playlist,
            "instrument.stingers.entries[0].event: 'muffled.snapshot' is not an event",
        ),
    ] {
        let error = targets(&event).unwrap_err();
        assert!(error.contains(refusal), "{error}");
        assert!(
            error.ends_with("and a stinger plays only an event"),
            "{error}"
        );
    }
}

#[test]
fn a_dialogue_line_that_names_no_event_is_refused_wherever_it_stands() {
    for (event, field) in [
        (
            dialogue("a.wav", Some("b.event")),
            "instrument.entries[0].event",
        ),
        (dialogue("a.event", Some("b.wav")), "instrument.fallback"),
    ] {
        let error = targets(&event).unwrap_err();
        assert!(error.contains(&format!("{field}: '")), "{error}");
        assert!(
            error.ends_with("and a dialogue line plays only an event"),
            "{error}"
        );
    }
}

#[test]
fn events_and_what_the_lookup_cannot_tell_pass() {
    let mut timed = single();
    timed.timeline.stingers = stingers("hit.event");
    assert_eq!(targets(&timed), Ok(()));
    assert_eq!(targets(&dialogue("a.event", None)), Ok(()));
    assert_eq!(targets(&dialogue("a.unknown", Some("b.unknown"))), Ok(()));
    // What an event nests or plays as a clip is no stinger or line.
    assert_eq!(targets(&nested("clip.wav")), Ok(()));
}

use acacia_audio_device::{EventCommand, Instrument};
