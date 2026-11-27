//! Virtual behaviour and its threshold, through the merge a document stage makes.

use acacia_audio::Instrument;
use acacia_audio_mixer::{
    event::virtual_behavior::VirtualBehavior, event::virtual_behavior::VirtualSettings,
};

use super::super::virtualization::*;
use super::{EVENT, authored, parse};

fn settings(text: &str) -> VirtualSettings {
    parse(text).timeline.virtualization
}

#[test]
fn each_behaviour_and_a_threshold_round_trip() {
    for (id, behavior) in [
        (KILL, VirtualBehavior::Kill),
        (FROM_BEGINNING, VirtualBehavior::PlayFromBeginning),
        (FROM_ELAPSED, VirtualBehavior::PlayFromElapsed),
    ] {
        let text = authored(EVENT, |event| {
            apply_click(event, id).unwrap();
            apply_threshold(event, "-48.5").unwrap();
        });
        assert!(text.starts_with("# Authored by hand.\n"), "{text}");
        parse(&text).validate().unwrap();
        assert_eq!(
            settings(&text),
            VirtualSettings {
                behavior,
                volume_threshold_db: Some(-48.5),
            }
        );
    }
}

#[test]
fn clearing_them_leaves_the_default_and_nothing_of_them_in_the_document() {
    let text = authored(EVENT, |event| {
        apply_click(event, KILL).unwrap();
        apply_threshold(event, "-48").unwrap();
    });
    let cleared = authored(&text, |event| {
        apply_click(event, CONTINUE).unwrap();
        apply_threshold(event, " ").unwrap();
    });
    assert!(!cleared.contains("virtualization"), "{cleared}");
    assert!(cleared.starts_with("# Authored by hand.\n"), "{cleared}");
    assert!(settings(&cleared).is_default());
    assert_eq!(parse(&cleared), parse(EVENT));
}

#[test]
fn the_rest_of_a_timeline_stays_where_it_is() {
    let timed = format!(
        "{EVENT}\n# The chorus.\n[timeline]\nmarkers = []\nregions = []\n\n[[timeline.actions]]\nposition_seconds = 1.0\n\n[timeline.actions.command]\ntype = \"set_global_parameter\"\nparameter = \"gain\"\nvalue = 1.0\n"
    );
    let text = authored(&timed, |event| {
        apply_click(event, FROM_ELAPSED).unwrap();
    });
    assert!(text.contains("# The chorus.\n"), "{text}");
    let event = parse(&text);
    assert_eq!(event.timeline.actions.len(), 1);
    assert_eq!(
        event.timeline.virtualization.behavior,
        VirtualBehavior::PlayFromElapsed
    );
}

#[test]
fn what_the_runtime_refuses_stays_refused() {
    let mut event = parse(EVENT);
    let before = event.clone();
    assert!(apply_threshold(&mut event, "soft").is_err());
    assert_eq!(
        event, before,
        "a threshold that does not read changes nothing"
    );

    assert!(apply_threshold(&mut event, "inf").is_err());
    assert_eq!(event, before, "the field takes only what the runtime would");

    event.timeline.virtualization.volume_threshold_db = Some(f32::INFINITY);
    assert!(event.validate().is_err(), "a threshold is finite");
}

#[test]
fn an_instrument_without_voices_has_none_to_make_virtual() {
    let mut event = parse(EVENT);
    event.instrument = Instrument::Snapshot {
        snapshot: "muffled".to_owned(),
        duration_seconds: None,
    };
    let before = event.clone();
    let refusal = apply_click(&mut event, KILL).unwrap_err();
    assert!(refusal.message.contains("holds no voices"), "{refusal:?}");
    assert!(apply_threshold(&mut event, "-48").is_err());
    assert_eq!(event, before);

    // The runtime refuses it on a document brought in by hand as well.
    event.timeline.virtualization.behavior = VirtualBehavior::Kill;
    assert!(event.validate().is_err());
}
