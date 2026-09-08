use super::*;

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
    h.events.set_pitch(id, 2.0).unwrap();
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
    h.events.set_pitch(id, 2.0).unwrap();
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
