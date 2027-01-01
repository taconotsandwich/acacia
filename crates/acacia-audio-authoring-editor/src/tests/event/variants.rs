//! The instruments that hold no voices, and what plays nothing without an
//! answer. The nesting a save refuses is acacia-audio's rule, held there to
//! the runtime.

use acacia_audio::engine::Validate;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use acacia_audio::{
    AudioEventDefinition, AudioFade, AudioMixerSettings, CurveShape, EventCommand, Instrument, TimelineAction,
};

use super::super::instrument_edit::{
    KIND_COMMAND, KIND_MULTI, KIND_NESTED, KIND_PROGRAMMER, KIND_SINGLE, KIND_SNAPSHOT, SENDS, apply_click, apply_text,
    dependency_rows, instrument_kind,
};
use super::super::programmer::{Audition, AuditionPlan, AuditionState, AuditionWorker};
use super::super::variants::*;
use super::{EVENT, authored, parse, wav};
use acacia_audio_session_editor::output::PreviewOutput;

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
    assert_eq!(overrides_text(&parse_overrides("f", "b=2\na=1").unwrap()), "a=1, b=2");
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
        fade: AudioFade {
            seconds: 0.5,
            shape: CurveShape::EaseOut,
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
    assert!(held_for_nothing.validate().is_err(), "a duration above zero");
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
            fade: AudioFade::IMMEDIATE,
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

fn programmer() -> AudioEventDefinition {
    with(Instrument::Programmer {
        name: "line".to_owned(),
    })
}

/// Pump until `done`, within what any machine manages.
fn pump_until(audition: &mut Audition, done: impl Fn(&AuditionState) -> bool) -> AuditionState {
    acacia_benchmark_support::wait_until("audition did not reach its expected state", None, || {
        let state = audition.pump();
        if done(&state) {
            return Some(state);
        }

        None
    })
}

fn audition(clip: Option<&Path>) -> Audition {
    Audition::start(programmer(), AudioMixerSettings::default(), clip, PreviewOutput::Manual).unwrap()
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
    assert_eq!(unanswered.holds(), (0, true), "no voice, and the event waits");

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

    acacia_benchmark_support::wait_until("no voice started", None, || {
        if answered.holds().0 != 0 {
            return Some(());
        }

        answered.pump();

        None
    });
    assert_eq!(answered.holds(), (1, true));

    answered.stop().unwrap();
    pump_until(&mut answered, |state| *state == AuditionState::Ended);

    acacia_benchmark_support::wait_until("the voice stayed", None, || {
        if answered.holds().0 == 0 {
            return Some(());
        }

        answered.pump();

        None
    });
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
        AudioMixerSettings::default(),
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
        config: AudioMixerSettings::default(),
        clip,
        output: PreviewOutput::Manual,
    }
}

/// Everything an audition of a short clip said, asked for only once its thread
/// has ended.
fn heard_late(output: PreviewOutput) -> Vec<AuditionState> {
    let folder = tempfile::tempdir().unwrap();
    let playing = Arc::new(AtomicBool::new(false));
    let plan = AuditionPlan {
        output,
        ..plan(Some(sound_file(&folder, 480)))
    };
    let worker = AuditionWorker::spawn(plan, playing.clone()).unwrap();
    acacia_benchmark_support::wait_until("the audition's thread did not end", None, || {
        (Arc::strong_count(&playing) == 1).then_some(())
    });
    std::iter::from_fn(|| worker.report()).collect()
}

fn hear(worker: &AuditionWorker, wanted: &AuditionState) {
    acacia_benchmark_support::wait_until(&format!("audition worker did not report {wanted:?}"), None, || {
        (worker.report().as_ref() == Some(wanted)).then_some(())
    });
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

/// A panel asks ten times a second, so a short clip can be over before it asks
/// again: it still hears what happened, one state at a time.
#[test]
fn a_panel_that_asks_late_hears_every_state_in_order() {
    let heard = heard_late(PreviewOutput::Manual);

    assert!(
        heard.ends_with(&[AuditionState::Playing, AuditionState::Ended]),
        "{heard:?}"
    );
}

#[test]
fn an_audition_nobody_could_hear_ends_with_the_reason() {
    let heard = heard_late(PreviewOutput::Unavailable);

    let [
        ..,
        AuditionState::Silent(while_playing),
        AuditionState::EndedUnheard(at_the_end),
    ] = heard.as_slice()
    else {
        panic!("{heard:?}");
    };
    assert_eq!(while_playing, at_the_end);
    let shown = AuditionState::EndedUnheard("no device".to_owned()).text();
    assert_eq!(shown, "Ended. Nothing could be heard: no device");
}
