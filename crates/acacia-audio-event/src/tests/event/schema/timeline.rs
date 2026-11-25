use super::*;
use acacia_audio_event_model::{schema::SegmentCues, schema::TimelineTempo};
use acacia_audio_mixer::{
    event::virtual_behavior::VirtualBehavior, event::virtual_behavior::VirtualSettings,
};

fn tempo() -> TimelineTempo {
    TimelineTempo {
        bpm: 96.0,
        beats_per_bar: 7,
        beat_unit: 8,
        offset_seconds: 0.25,
    }
}

fn cues() -> SegmentCues {
    SegmentCues {
        entry_seconds: 1.0,
        exit_seconds: Some(9.0),
    }
}

fn virtual_settings() -> VirtualSettings {
    VirtualSettings {
        behavior: VirtualBehavior::PlayFromElapsed,
        volume_threshold_db: Some(-60.0),
    }
}

#[test]
fn timeline_types_round_trip() {
    round_trip(&tempo());
    round_trip(&TimelineTempo::default());
    round_trip(&cues());
    round_trip(&SegmentCues::default());
    round_trip(&stingers());
    round_trip(&stingers().entries[0]);
    round_trip(&virtual_settings());
    for behavior in [
        VirtualBehavior::Continue,
        VirtualBehavior::Kill,
        VirtualBehavior::PlayFromBeginning,
        VirtualBehavior::PlayFromElapsed,
    ] {
        round_trip(&behavior);
    }
    round_trip(&event_destination());
    round_trip(&TransitionDestination::Event {
        event: "audio://next".into(),
        marker: None,
        offset_seconds: 0.0,
        sync: MusicSync::default(),
    });
    let timeline = Timeline {
        tempo: Some(tempo()),
        cues: Some(cues()),
        stingers: stingers(),
        virtualization: virtual_settings(),
        ..Default::default()
    };
    round_trip(&timeline);
    timeline.validate().unwrap();
}

#[test]
fn tempo_rejects_invalid_data() {
    let cases: Edits<TimelineTempo, 5> = [
        (|tempo| tempo.bpm = 0.0, "tempo.bpm"),
        (|tempo| tempo.bpm = f64::NAN, "tempo.bpm"),
        (|tempo| tempo.beats_per_bar = 0, "tempo.beats_per_bar"),
        (|tempo| tempo.beat_unit = 0, "tempo.beats_per_bar"),
        (|tempo| tempo.offset_seconds = -1.0, "tempo.offset_seconds"),
    ];
    for (edit, expected) in cases {
        let mut invalid = tempo();
        edit(&mut invalid);
        let timeline = Timeline {
            tempo: Some(invalid),
            ..Default::default()
        };
        assert_invalid(timeline.validate(), expected);
    }
}

#[test]
fn cues_reject_invalid_data() {
    for (entry_seconds, exit_seconds, expected) in [
        (-1.0, None, "cues.entry_seconds"),
        (f64::NAN, None, "cues.entry_seconds"),
        (2.0, Some(2.0), "cues.exit_seconds"),
        (2.0, Some(1.0), "cues.exit_seconds"),
        (2.0, Some(f64::INFINITY), "cues.exit_seconds"),
    ] {
        let timeline = Timeline {
            cues: Some(SegmentCues {
                entry_seconds,
                exit_seconds,
            }),
            ..Default::default()
        };
        assert_invalid(timeline.validate(), expected);
    }
}

#[test]
fn stinger_tables_reject_invalid_data() {
    let cases: Edits<StingerTable, 5> = [
        (
            |table| table.entries[0].trigger.clear(),
            "entries[0].trigger",
        ),
        (|table| table.entries[0].event.clear(), "entries[0].event"),
        (
            |table| table.entries[0].dont_repeat_seconds = -1.0,
            "entries[0].dont_repeat_seconds",
        ),
        (
            |table| {
                table.entries[0].sync = MusicSync::NextCue {
                    name: String::new(),
                }
            },
            "entries[0].sync",
        ),
        (
            |table| {
                let entry = table.entries[0].clone();
                table.entries.push(entry);
            },
            "entries[1].trigger",
        ),
    ];
    for (edit, expected) in cases {
        let mut table = stingers();
        edit(&mut table);
        let timeline = Timeline {
            stingers: table,
            ..Default::default()
        };
        assert_invalid(timeline.validate(), expected);
    }
}

#[test]
fn virtual_settings_reject_invalid_thresholds() {
    let timeline = Timeline {
        virtualization: VirtualSettings {
            volume_threshold_db: Some(f32::NAN),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_invalid(timeline.validate(), "virtualization.volume_threshold_db");
}

#[test]
fn voiceless_instruments_reject_timeline_music_data() {
    let mut definition = event(Instrument::Nested {
        event: "audio://child".into(),
        parameters: BTreeMap::new(),
        inherit_parameters: false,
        inherit_bus: false,
    });
    definition.timeline.tempo = Some(tempo());
    assert_invalid(definition.validate(), "cannot hold voice presets");
}

#[test]
fn event_destinations_validate_their_data() {
    let mut definition = single();
    definition.timeline.transitions = vec![transition(event_destination())];
    definition.validate().unwrap();

    for (destination, expected) in [
        (
            TransitionDestination::Event {
                event: String::new(),
                marker: None,
                offset_seconds: 0.0,
                sync: MusicSync::default(),
            },
            "must name an event",
        ),
        (
            TransitionDestination::Event {
                event: "audio://next".into(),
                marker: Some(String::new()),
                offset_seconds: 0.0,
                sync: MusicSync::default(),
            },
            "must name an event",
        ),
        (
            TransitionDestination::Event {
                event: "audio://next".into(),
                marker: None,
                offset_seconds: -1.0,
                sync: MusicSync::default(),
            },
            "destination position",
        ),
        (
            TransitionDestination::Event {
                event: "audio://next".into(),
                marker: None,
                offset_seconds: f64::NAN,
                sync: MusicSync::default(),
            },
            "destination position",
        ),
    ] {
        let mut definition = single();
        definition.timeline.transitions = vec![transition(destination)];
        assert_invalid(definition.validate(), expected);
    }
}

#[test]
fn transition_instruments_stay_plain_clips() {
    for instrument in [
        EventLayer {
            event: Some("audio://event".into()),
            ..Default::default()
        },
        EventLayer {
            crossfade: Some(crossfade("Distance")),
            ..layer("audio://clip")
        },
    ] {
        let mut jump = transition(event_destination());
        jump.instrument = Some(instrument);
        let mut definition = single();
        definition.timeline.transitions = vec![jump];
        assert_invalid(definition.validate(), "must be a plain clip");
    }
}
