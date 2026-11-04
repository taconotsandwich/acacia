//! A multi instrument's sequence, through the merge a document stage makes and
//! the runtime that plays it.

use std::sync::Arc;

use acacia_audio::event::{SequenceMode, SequenceSettings};
use acacia_audio::{AudioEventDefinition, Fade, FadeShape, Instrument, Region, SelectionMode};

use super::super::sequence::{
    CLIPS, EVENTS, ITEM_CROSSFADE, LOOP_COUNT, MODE_CONTINUOUS, MODE_OFF, MODE_STEP, apply_click,
    apply_text, refused_loop_region,
};
use super::{EVENT, Runtime, SEED, authored, parse};

fn multi() -> String {
    authored(EVENT, |event| {
        event.instrument = Instrument::Multi {
            clips: vec!["one".to_owned(), "two".to_owned()],
            selection: SelectionMode::Random,
            events: Vec::new(),
            sequence: None,
        };
    })
}

fn sequence_of(event: &AudioEventDefinition) -> (SelectionMode, Option<SequenceSettings>) {
    let Instrument::Multi {
        selection,
        sequence,
        ..
    } = &event.instrument
    else {
        panic!("the event is a multi instrument");
    };
    (*selection, *sequence)
}

#[test]
fn a_continuous_sequence_round_trips_in_the_runtimes_types() {
    let base = multi();
    let text = authored(&base, |event| {
        apply_click(event, MODE_CONTINUOUS).unwrap();
        apply_text(event, LOOP_COUNT, " 3 ").unwrap();
        apply_text(event, ITEM_CROSSFADE, "0.5 s_curve").unwrap();
    });
    assert!(text.starts_with("# Authored by hand.\n"), "{text}");
    let event = parse(&text);
    event.validate().unwrap();
    assert_eq!(
        sequence_of(&event),
        (
            SelectionMode::Sequential,
            Some(SequenceSettings {
                mode: SequenceMode::Continuous,
                loop_count: 3,
                item_crossfade: Fade {
                    seconds: 0.5,
                    shape: FadeShape::SCurve,
                },
            })
        )
    );

    // Turning it off leaves how the clips were being picked to the author.
    let off = authored(&text, |event| apply_click(event, MODE_OFF).unwrap());
    let event = parse(&off);
    event.validate().unwrap();
    assert_eq!(sequence_of(&event), (SelectionMode::Sequential, None));
    assert!(!off.contains("loop_count"), "{off}");
}

#[test]
fn settings_need_a_sequence_and_a_sequence_needs_a_multi() {
    let mut event = parse(&multi());
    let refused = apply_text(&mut event, LOOP_COUNT, "2").unwrap_err();
    assert!(
        refused.message.contains("no sequence"),
        "{}",
        refused.message
    );

    apply_click(&mut event, MODE_STEP).unwrap();
    let refused = apply_text(&mut event, LOOP_COUNT, "two").unwrap_err();
    assert!(
        refused.message.contains("whole number"),
        "{}",
        refused.message
    );
    let refused = apply_text(&mut event, ITEM_CROSSFADE, "-1").unwrap_err();
    assert!(refused.message.contains("negative"), "{}", refused.message);

    let mut single = parse(EVENT);
    let refused = apply_click(&mut single, MODE_STEP).unwrap_err();
    assert!(refused.message.contains("multi"), "{}", refused.message);
    let refused = apply_text(&mut single, CLIPS, "one").unwrap_err();
    assert!(refused.message.contains("multi"), "{}", refused.message);
}

#[test]
fn a_nested_event_takes_its_turn_after_the_clips() {
    let text = authored(&multi(), |event| {
        apply_click(event, MODE_STEP).unwrap();
        apply_text(event, EVENTS, "\n nested \n").unwrap();
    });
    let event = parse(&text);
    event.validate().unwrap();
    let Instrument::Multi { events, .. } = &event.instrument else {
        panic!("the event is a multi instrument");
    };
    assert_eq!(events, &["nested".to_owned()]);

    let mut runtime = Runtime::new(SEED);
    runtime.clip("one", 4);
    runtime.clip("two", 8);
    runtime.clip("three", 16);
    let mut nested = parse(EVENT);
    nested.instrument = Instrument::Single {
        clip: "three".to_owned(),
    };
    runtime.event("nested", nested);
    let event = Arc::new(event);
    let mut played = Vec::new();
    for _ in 0..4 {
        runtime.start(&event);
        runtime.tick();
        runtime.tick();
        played.extend(runtime.played());
    }
    assert_eq!(played, [4, 8, 16, 4]);
}

#[test]
fn saving_refuses_the_loop_region_the_runtime_would() {
    let mut event = parse(&multi());
    event.timeline.loop_region = Some(Region {
        name: "loop".to_owned(),
        start: 0.0,
        end: 1.0,
    });
    apply_click(&mut event, MODE_CONTINUOUS).unwrap();
    // The definition alone reads as valid; only the runtime's gate refuses it.
    event.validate().unwrap();
    assert!(refused_loop_region(&event));
    let mut runtime = Runtime::new(SEED);
    assert!(runtime.events.create(Arc::new(event.clone())).is_err());

    apply_click(&mut event, MODE_STEP).unwrap();
    assert!(!refused_loop_region(&event));
    assert!(runtime.events.create(Arc::new(event)).is_ok());
}
