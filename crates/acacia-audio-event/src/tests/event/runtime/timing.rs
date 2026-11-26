use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::AudioNotice;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;

fn loop_definition() -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
    definition.timeline.loop_region = Some(Region {
        name: "sustain".into(),
        start: 0.002,
        end: 0.004,
    });
    definition.timeline.markers = [0.0, 0.002, 0.003, 0.004, 0.006]
        .into_iter()
        .enumerate()
        .map(|(index, position_seconds)| Marker {
            name: index.to_string(),
            position_seconds,
        })
        .collect();
    definition
}

fn markers(h: &mut Harness) -> Vec<(u32, u64)> {
    h.events
        .drain_notices()
        .filter_map(|notice| {
            if let AudioNotice::Marker {
                marker, dsp_sample, ..
            } = notice
            {
                Some((marker, dsp_sample))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn pitched_event_repeats_loop_markers_then_plays_the_outro_after_key_off() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let id = h.events.create(Arc::new(loop_definition())).unwrap();
    h.events.set_playback_rate(id, 2.0).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(150);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Sustaining);
    assert!((h.events.timeline_position(id) - 108.0 / 48_000.0).abs() < 1e-9);
    assert_eq!(
        markers(&mut h),
        [(0, 0), (1, 48), (2, 72), (1, 96), (2, 120), (1, 144)]
    );
    h.events.key_off(id).unwrap();
    h.tick();
    h.render(500);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!((h.events.timeline_position(id) - 0.01).abs() < 1e-9);
    assert_eq!(markers(&mut h), [(2, 168), (3, 192), (4, 240)]);
}

#[test]
fn callback_timeline_and_markers_freeze_with_the_bus_and_follow_pitch_changes() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
    definition.timeline.markers = vec![Marker {
        name: "cue".into(),
        position_seconds: 0.02,
    }];
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.01).abs() < 1e-9);
    let master = h.mixer.find_bus("Master").unwrap();
    h.mixer.set_bus_paused(master, true).unwrap();
    h.render(960);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.01).abs() < 1e-9);
    assert!(markers(&mut h).is_empty());
    h.mixer.set_bus_paused(master, false).unwrap();
    h.events.set_playback_rate(id, 2.0).unwrap();
    h.tick();
    h.render(481);
    h.tick();
    assert_eq!(markers(&mut h), [(0, 1680)]);
    assert!((h.events.timeline_position(id) - 1442.0 / 48_000.0).abs() < 1e-9);
}

#[test]
fn event_key_off_retries_a_full_command_queue_and_only_sends_once() {
    let mut h = Harness::new(1);
    h.clip("tone", 480);
    let id = h.events.create(Arc::new(loop_definition())).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.events.key_off(id).unwrap();
    h.tick();
    h.render(200);
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    h.render(500);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn key_off_before_the_first_voice_skips_the_sustain_loop() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let id = h.events.create(Arc::new(loop_definition())).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.events.key_off(id).unwrap();
    h.tick();
    h.render(500);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(
        markers(&mut h),
        [(0, 0), (1, 96), (2, 144), (3, 192), (4, 288)]
    );
}

fn marked_definition(positions: &[f32]) -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
    definition.timeline.markers = positions
        .iter()
        .enumerate()
        .map(|(index, position_seconds)| Marker {
            name: index.to_string(),
            position_seconds: *position_seconds,
        })
        .collect();
    definition
}

#[test]
fn timeline_seek_moves_a_playing_event_and_fires_markers_from_there() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(marked_definition(&[0.0, 0.25, 0.5, 0.75])))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    assert_eq!(markers(&mut h), [(0, 0)]);

    h.events.set_timeline_position(id, 0.5).unwrap();
    assert_eq!(h.events.timeline_position(id), 0.5);
    h.tick();
    h.render(480);
    h.tick();

    // The jump lands after the 96 frame seek ramp; the marker under it fires
    // there and the one it skipped never does.
    assert_eq!(markers(&mut h), [(2, 576)]);
    assert!((h.events.timeline_position(id) - (0.5 + 384.0 / 48_000.0)).abs() < 1e-9);
    assert_eq!(h.events.state(id), EventState::Playing);
    h.render(12_000);
    h.tick();
    assert_eq!(markers(&mut h), [(3, 12_576)]);
}

#[test]
fn timeline_seek_before_start_begins_the_event_there() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    let id = h
        .events
        .create(Arc::new(marked_definition(&[0.0, 0.25, 0.5])))
        .unwrap();
    h.events.set_timeline_position(id, 0.25).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    assert_eq!(h.events.timeline_position(id), 0.25);
    h.tick();
    h.render(480);
    h.tick();

    assert_eq!(markers(&mut h), [(1, 0)]);
    assert!((h.events.timeline_position(id) - 0.26).abs() < 1e-9);
    h.render(12_000);
    h.tick();
    assert_eq!(markers(&mut h), [(2, 12_000)]);
}

#[test]
fn timeline_seek_inside_the_loop_region_keeps_sustaining() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let id = h.events.create(Arc::new(loop_definition())).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(150);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Sustaining);
    assert_eq!(markers(&mut h), [(0, 0), (1, 96), (2, 144)]);

    h.events.set_timeline_position(id, 0.003).unwrap();
    h.tick();
    h.render(300);
    h.tick();

    // The loop wraps once more during the ramp, then the jump lands on the
    // marker at frame 144 at sample 246 and the region keeps repeating.
    assert_eq!(h.events.state(id), EventState::Sustaining);
    assert_eq!(
        markers(&mut h),
        [
            (1, 192),
            (2, 240),
            (2, 246),
            (1, 294),
            (2, 342),
            (1, 390),
            (2, 438)
        ]
    );
    assert!((h.events.timeline_position(id) - 156.0 / 48_000.0).abs() < 1e-9);
}

#[test]
fn timeline_seek_past_the_end_stops_the_event() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single {
            clip: "tone".into(),
        })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(100);
    h.tick();

    h.events.set_timeline_position(id, 1.0).unwrap();
    h.tick();
    h.render(100);
    h.tick();

    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instance(id).unwrap().error(), None);
    assert!(
        h.events
            .drain_notices()
            .any(|notice| notice == AudioNotice::EventStopped { event: id })
    );
}

#[test]
fn timeline_seek_rejects_bad_positions_scatterers_and_unknown_events() {
    let mut h = Harness::new(32);
    h.clip("tone", 480);
    let single = h
        .events
        .create(Arc::new(definition(Instrument::Single {
            clip: "tone".into(),
        })))
        .unwrap();
    let scatterer = h
        .events
        .create(Arc::new(definition(Instrument::Scatterer {
            clips: vec!["tone".into()],
            interval_seconds: (0.0, 0.0),
            spread: 0.0,
            count: 2,
        })))
        .unwrap();

    for bad in [f64::NAN, f64::INFINITY, -0.5] {
        assert!(h.events.set_timeline_position(single, bad).is_err());
    }
    assert!(h.events.set_timeline_position(scatterer, 0.5).is_err());
    assert!(
        h.events
            .set_timeline_position(AudioEventId(999), 0.5)
            .is_err()
    );
    assert_eq!(h.events.timeline_position(single), 0.0);
}
