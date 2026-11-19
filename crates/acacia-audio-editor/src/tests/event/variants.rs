//! The instruments that hold no voices, what plays nothing without an answer,
//! and the references a save refuses because the runtime would.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use acacia_audio::event::{ChildOptions, SwitchCase, SwitchContainer};
use acacia_audio::{
    AudioConfig, AudioEventDefinition, EventCommand, EventLayer, Fade, FadeShape, Instrument,
    SelectionMode, TimelineAction,
};

use super::super::instrument_edit::{
    KIND_COMMAND, KIND_MULTI, KIND_NESTED, KIND_PROGRAMMER, KIND_SINGLE, KIND_SNAPSHOT, SENDS,
    apply_click, apply_text, dependency_rows, instrument_kind,
};
use super::super::programmer::{Audition, AuditionPlan, AuditionState, AuditionWorker};
use super::super::references::{reference_problem, started_references};
use super::super::variants::*;
use super::{EVENT, Runtime, SEED, authored, parse, wav};
use crate::preview::PreviewOutput;

const CYCLE: &str = "event reference cycle";

fn with(instrument: Instrument) -> AudioEventDefinition {
    let mut event = parse(EVENT);
    event.instrument = instrument;
    event
}

fn nested(reference: &str) -> AudioEventDefinition {
    with(Instrument::Nested {
        event: reference.to_owned(),
        parameters: BTreeMap::new(),
        inherit_parameters: false,
        inherit_bus: false,
    })
}

#[test]
fn a_nested_instrument_persists_through_the_document_and_validates() {
    let text = authored(EVENT, |event| {
        apply_click(event, KIND_NESTED).unwrap();
        apply_text(event, NESTED_EVENT, " child ").unwrap();
        apply_text(event, NESTED_PARAMETERS, "pitch=0.5, gain=1").unwrap();
        apply_click(event, NESTED_INHERIT_BUS).unwrap();
    });
    assert!(text.starts_with("# Authored by hand.\n"), "{text}");
    let event = parse(&text);
    event.validate().unwrap();
    let parameters = BTreeMap::from([("gain".to_owned(), 1.0), ("pitch".to_owned(), 0.5)]);
    assert_eq!(
        event.instrument,
        Instrument::Nested {
            event: "child".to_owned(),
            parameters,
            inherit_parameters: false,
            inherit_bus: true,
        }
    );
    assert_eq!(
        overrides_text(&parse_overrides("f", "b=2\na=1").unwrap()),
        "a=1, b=2"
    );
    assert!(parse_overrides("f", "pitch").is_err());
}

#[test]
fn a_command_keeps_what_its_kinds_share_and_each_validates() {
    let mut event = parse(EVENT);
    apply_click(&mut event, KIND_COMMAND).unwrap();
    apply_text(&mut event, COMMAND_EVENT, "target").unwrap();
    apply_text(&mut event, COMMAND_PARAMETERS, "gain=0.5").unwrap();
    event.validate().unwrap();

    apply_click(&mut event, COMMAND_STOP).unwrap();
    apply_text(&mut event, COMMAND_FADE, "0.5 ease_out").unwrap();
    let stop = EventCommand::StopEvent {
        event: "target".to_owned(),
        fade: Fade {
            seconds: 0.5,
            shape: FadeShape::EaseOut,
        },
    };
    assert_eq!(event.instrument, Instrument::Command { command: stop });
    event.validate().unwrap();

    apply_click(&mut event, COMMAND_SET).unwrap();
    apply_text(&mut event, COMMAND_PARAMETER, "gain").unwrap();
    apply_text(&mut event, COMMAND_VALUE, "0.25").unwrap();
    event.validate().unwrap();

    apply_click(&mut event, COMMAND_SET_GLOBAL).unwrap();
    let global = EventCommand::SetGlobalParameter {
        parameter: "gain".to_owned(),
        value: 0.25,
    };
    assert_eq!(event.instrument, Instrument::Command { command: global });
    assert!(
        apply_text(&mut event, COMMAND_EVENT, "target").is_err(),
        "a global parameter names no event"
    );

    let text = authored(EVENT, |authored| *authored = event.clone());
    assert_eq!(parse(&text), event);
}

#[test]
fn a_snapshot_instrument_persists_its_reference_and_duration() {
    let text = authored(EVENT, |event| {
        apply_click(event, KIND_SNAPSHOT).unwrap();
        apply_text(event, SNAPSHOT_REFERENCE, "muffled").unwrap();
        apply_text(event, SNAPSHOT_DURATION, "2.5").unwrap();
    });
    let event = parse(&text);
    event.validate().unwrap();
    assert_eq!(
        event.instrument,
        Instrument::Snapshot {
            snapshot: "muffled".to_owned(),
            duration_seconds: Some(2.5),
        }
    );

    let held = authored(&text, |event| {
        apply_text(event, SNAPSHOT_DURATION, "").unwrap();
    });
    assert!(!held.contains("duration_seconds"), "{held}");
    parse(&held).validate().unwrap();
}

#[test]
fn a_new_programmer_instrument_is_named_for_its_event() {
    let text = authored(EVENT, |event| {
        apply_click(event, KIND_PROGRAMMER).unwrap();
    });
    let mut event = parse(&text);
    event.validate().unwrap();
    assert_eq!(
        event.instrument,
        Instrument::Programmer {
            name: "step".to_owned()
        }
    );
    apply_text(&mut event, PROGRAMMER_NAME, "line").unwrap();
    assert_eq!(
        event.instrument,
        Instrument::Programmer {
            name: "line".to_owned()
        }
    );
}

#[test]
fn a_kind_without_voices_refuses_an_event_that_holds_what_it_cannot() {
    let mut sending = parse(EVENT);
    apply_text(&mut sending, SENDS, "1=0.5").unwrap();
    let before = sending.clone();
    for kind in [KIND_NESTED, KIND_COMMAND, KIND_SNAPSHOT] {
        let refusal = apply_click(&mut sending, kind).unwrap_err();
        assert!(refusal.message.contains("holds no voices"), "{refusal:?}");
        assert_eq!(sending, before, "a refused kind leaves the event alone");
    }
    // The runtime refuses the same thing, so the panel only says it sooner.
    let mut forced = before.clone();
    forced.instrument = nested("child").instrument;
    assert!(forced.validate().is_err());

    apply_click(&mut sending, KIND_PROGRAMMER).unwrap();
    assert_eq!(instrument_kind(&sending.instrument), "programmer");

    let mut timed = parse(EVENT);
    timed.timeline.actions.push(TimelineAction {
        position_seconds: 1.0,
        command: EventCommand::SetGlobalParameter {
            parameter: "gain".to_owned(),
            value: 1.0,
        },
    });
    assert!(apply_click(&mut timed, KIND_NESTED).is_err());
}

#[test]
fn an_instrument_without_voices_converts_back_to_one_with_them() {
    let mut event = nested("child");
    for kind in [KIND_SINGLE, KIND_COMMAND, KIND_MULTI, KIND_SNAPSHOT] {
        apply_click(&mut event, kind).unwrap();
    }
    assert_eq!(instrument_kind(&event.instrument), "snapshot");
    assert!(!restriction(&event.instrument).is_empty());
}

#[test]
fn what_the_runtime_refuses_of_these_instruments_stays_refused() {
    let many: BTreeMap<String, f32> = (0..65).map(|at| (format!("p{at}"), 0.0)).collect();
    let mut crowded = nested("child");
    if let Instrument::Nested { parameters, .. } = &mut crowded.instrument {
        *parameters = many;
    }
    assert!(crowded.validate().is_err(), "at most 64 overrides");

    let held_for_nothing = with(Instrument::Snapshot {
        snapshot: "muffled".to_owned(),
        duration_seconds: Some(0.0),
    });
    assert!(
        held_for_nothing.validate().is_err(),
        "a duration above zero"
    );
}

#[test]
fn dependencies_name_nested_events_command_targets_and_snapshots() {
    let known = |reference: &str| reference != "gone";
    assert_eq!(dependency_rows(&nested("child"), known), "child");
    assert_eq!(dependency_rows(&nested("gone"), known), "gone (missing)");
    let snapshot = with(Instrument::Snapshot {
        snapshot: "gone".to_owned(),
        duration_seconds: None,
    });
    assert_eq!(dependency_rows(&snapshot, known), "gone (missing)");
    for command in [
        EventCommand::StartEvent {
            event: "target".to_owned(),
            parameters: BTreeMap::new(),
        },
        EventCommand::StopEvent {
            event: "target".to_owned(),
            fade: Fade::NONE,
        },
        EventCommand::SetParameter {
            event: "target".to_owned(),
            parameter: "gain".to_owned(),
            value: 1.0,
        },
    ] {
        let event = with(Instrument::Command { command });
        assert_eq!(dependency_rows(&event, known), "target");
    }
    let global = with(Instrument::Command {
        command: EventCommand::SetGlobalParameter {
            parameter: "gain".to_owned(),
            value: 1.0,
        },
    });
    assert_eq!(dependency_rows(&global, known), "");
}

/// What the walk finds in a project of `project` and the document at `own`.
fn walk(
    own: &str,
    event: &AudioEventDefinition,
    project: &[(&str, AudioEventDefinition)],
) -> Option<String> {
    let mut documents: HashMap<&str, &AudioEventDefinition> =
        project.iter().map(|(path, event)| (*path, event)).collect();
    documents.insert(own, event);
    reference_problem(own, event, &|reference: &str| {
        documents
            .get(reference)
            .map(|event| (reference.to_owned(), AudioEventDefinition::clone(event)))
    })
}

#[test]
fn an_event_that_nests_itself_is_refused_as_the_runtime_refuses_it() {
    let own = nested("a");
    let problem = walk("a", &own, &[]);
    assert_eq!(
        problem.as_deref(),
        Some("event reference cycle: a starts a")
    );

    let mut runtime = Runtime::new(SEED);
    runtime.event("a", own);
    let definition = runtime.definition("a");
    let id = runtime.start(&definition);
    runtime.tick();
    let error = runtime
        .events
        .instance(id)
        .unwrap()
        .error()
        .unwrap()
        .to_owned();
    assert!(error.contains(CYCLE), "{error}");
}

#[test]
fn an_event_that_comes_back_through_another_is_refused_as_the_runtime_refuses_it() {
    let (a, b) = (nested("b"), nested("a"));
    let problem = walk("a", &a, &[("b", b.clone())]);
    assert_eq!(
        problem.as_deref(),
        Some("event reference cycle: a starts b starts a")
    );

    let mut runtime = Runtime::new(SEED);
    runtime.event("a", a);
    runtime.event("b", b);
    let definition = runtime.definition("a");
    let id = runtime.start(&definition);
    for _ in 0..8 {
        runtime.tick();
    }
    let error = runtime
        .events
        .instance(id)
        .unwrap()
        .error()
        .unwrap()
        .to_owned();
    assert!(error.contains(CYCLE), "{error}");
}

#[test]
fn every_way_of_starting_an_event_counts_toward_a_cycle() {
    let layered = with(Instrument::Layered {
        layers: vec![EventLayer {
            event: Some("a".to_owned()),
            ..EventLayer::default()
        }],
    });
    let multi = with(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: vec!["a".to_owned()],
        sequence: None,
    });
    let command = with(Instrument::Command {
        command: EventCommand::StartEvent {
            event: "a".to_owned(),
            parameters: BTreeMap::new(),
        },
    });
    let switch = |cases: Vec<SwitchCase>, default_event: Option<String>| {
        with(Instrument::Switch(SwitchContainer {
            parameter: "surface".to_owned(),
            cases,
            default_event,
            crossfade: Fade::NONE,
            child: ChildOptions::default(),
        }))
    };
    let case = switch(
        vec![SwitchCase {
            label: "grass".to_owned(),
            event: "a".to_owned(),
        }],
        None,
    );
    let default = switch(Vec::new(), Some("a".to_owned()));
    let mut acted = parse(EVENT);
    acted.timeline.actions.push(TimelineAction {
        position_seconds: 1.0,
        command: EventCommand::StartEvent {
            event: "a".to_owned(),
            parameters: BTreeMap::new(),
        },
    });
    for event in [nested("a"), layered, multi, command, case, default, acted] {
        let problem = walk("a", &event, &[]);
        assert!(
            problem.as_deref().is_some_and(|text| text.contains(CYCLE)),
            "{:?} starts itself",
            event.instrument
        );
    }
}

#[test]
fn stopping_or_setting_an_event_starts_nothing() {
    for command in [
        EventCommand::StopEvent {
            event: "a".to_owned(),
            fade: Fade::NONE,
        },
        EventCommand::SetParameter {
            event: "a".to_owned(),
            parameter: "gain".to_owned(),
            value: 1.0,
        },
    ] {
        let as_instrument = with(Instrument::Command {
            command: command.clone(),
        });
        assert_eq!(started_references(&as_instrument), Vec::<String>::new());
        assert_eq!(walk("a", &as_instrument, &[]), None);

        let mut as_action = parse(EVENT);
        as_action.timeline.actions.push(TimelineAction {
            position_seconds: 1.0,
            command,
        });
        assert_eq!(walk("a", &as_action, &[]), None);
    }
}

#[test]
fn a_transition_back_to_its_own_event_is_no_cycle() {
    let text = format!(
        "{EVENT}\n[[timeline.transitions]]\nname = \"again\"\n\n[timeline.transitions.destination]\ntype = \"event\"\nevent = \"a\"\n"
    );
    let event = parse(&text);
    assert_eq!(event.asset_references().collect::<Vec<_>>(), ["one", "a"]);
    assert_eq!(walk("a", &event, &[]), None);
}

#[test]
fn an_event_two_others_share_is_no_cycle() {
    let top = with(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: vec!["b".to_owned(), "c".to_owned()],
        sequence: None,
    });
    let project = [("b", nested("d")), ("c", nested("d")), ("d", parse(EVENT))];
    assert_eq!(walk("a", &top, &project), None);
}

/// `levels` events, each nesting the next, the last with a clip of its own.
fn chain(levels: usize) -> Vec<(String, AudioEventDefinition)> {
    (0..levels)
        .map(|level| {
            let event = if level + 1 == levels {
                parse(EVENT)
            } else {
                nested(&format!("e{}", level + 1))
            };
            (format!("e{level}"), event)
        })
        .collect()
}

/// Whether the runtime reaches the clip at the bottom of `levels` levels.
fn plays(levels: usize) -> bool {
    let mut runtime = Runtime::new(SEED);
    runtime.clip("one", 4);
    for (path, event) in chain(levels) {
        runtime.event(&path, event);
    }
    let definition = runtime.definition("e0");
    runtime.start(&definition);
    for _ in 0..levels * 2 {
        runtime.tick();
    }
    !runtime.voices().is_empty()
}

fn refused(levels: usize) -> bool {
    let events = chain(levels);
    let project: Vec<(&str, AudioEventDefinition)> = events
        .iter()
        .map(|(path, event)| (path.as_str(), event.clone()))
        .collect();
    walk("e0", &events[0].1, &project).is_some()
}

#[test]
fn the_deepest_nesting_saved_is_the_deepest_the_runtime_plays() {
    assert!(plays(16));
    assert!(!refused(16));
    assert!(!plays(17));
    assert!(refused(17));
}

fn programmer() -> AudioEventDefinition {
    with(Instrument::Programmer {
        name: "line".to_owned(),
    })
}

/// Pump until `done`, within what any machine manages.
fn pump_until(audition: &mut Audition, done: impl Fn(&AuditionState) -> bool) -> AuditionState {
    let start = Instant::now();
    loop {
        let state = audition.pump();
        if done(&state) {
            return state;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the audition stayed at {state:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn audition(clip: Option<&Path>) -> Audition {
    Audition::start(
        programmer(),
        AudioConfig::default(),
        clip,
        PreviewOutput::Manual,
    )
    .unwrap()
}

fn sound_file(folder: &tempfile::TempDir, frames: u32) -> std::path::PathBuf {
    let file = folder.path().join("line.wav");
    std::fs::write(&file, wav(frames)).unwrap();
    file
}

#[test]
fn a_request_nothing_answers_stays_silent_until_stopped_and_leaves_nothing() {
    let mut unanswered = audition(None);
    assert_eq!(unanswered.state(), AuditionState::Starting);
    pump_until(&mut unanswered, |state| *state != AuditionState::Starting);
    assert_eq!(unanswered.state(), AuditionState::Unanswered);
    for _ in 0..16 {
        assert_eq!(unanswered.pump(), AuditionState::Unanswered);
    }
    assert_eq!(
        unanswered.holds(),
        (0, true),
        "no voice, and the event waits"
    );

    unanswered.stop().unwrap();
    pump_until(&mut unanswered, |state| *state == AuditionState::Ended);
    assert_eq!(unanswered.holds(), (0, false));
}

#[test]
fn a_bound_clip_answers_the_request_and_stopping_leaves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let file = sound_file(&folder, 48_000 * 60);
    let mut answered = audition(Some(&file));
    pump_until(&mut answered, |state| *state == AuditionState::Playing);
    let start = Instant::now();
    while answered.holds().0 == 0 {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "no voice started"
        );
        answered.pump();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(answered.holds(), (1, true));

    answered.stop().unwrap();
    pump_until(&mut answered, |state| *state == AuditionState::Ended);
    let start = Instant::now();
    while answered.holds().0 != 0 {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the voice stayed"
        );
        answered.pump();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(answered.holds(), (0, false));
}

#[test]
fn an_answered_audition_ends_with_its_clip() {
    let folder = tempfile::tempdir().unwrap();
    let file = sound_file(&folder, 480);
    let mut answered = audition(Some(&file));
    pump_until(&mut answered, |state| *state == AuditionState::Ended);
}

#[test]
fn a_clip_that_is_no_sound_fails_before_anything_plays() {
    let reason = Audition::start(
        programmer(),
        AudioConfig::default(),
        Some(Path::new("line.txt")),
        PreviewOutput::Manual,
    )
    .err()
    .unwrap();
    assert!(reason.contains("not a sound file"), "{reason}");
}

fn plan(clip: Option<std::path::PathBuf>) -> AuditionPlan {
    AuditionPlan {
        definition: programmer(),
        config: AudioConfig::default(),
        clip,
        output: PreviewOutput::Manual,
    }
}

fn hear(worker: &AuditionWorker, wanted: &AuditionState) {
    let start = Instant::now();
    while worker.report().as_ref() != Some(wanted) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "never {wanted:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn ending_an_audition_ends_its_thread() {
    let playing = Arc::new(AtomicBool::new(false));
    let mut worker = AuditionWorker::spawn(plan(None), playing).unwrap();
    hear(&worker, &AuditionState::Unanswered);
    assert!(worker.end(), "the thread is gone");
}

#[test]
fn an_audition_the_game_takes_over_ends_by_itself() {
    let playing = Arc::new(AtomicBool::new(false));
    let mut worker = AuditionWorker::spawn(plan(None), playing.clone()).unwrap();
    hear(&worker, &AuditionState::Unanswered);
    playing.store(true, std::sync::atomic::Ordering::Release);
    hear(
        &worker,
        &AuditionState::Failed("The game is playing, and has the output.".to_owned()),
    );
    assert!(worker.end());
}
