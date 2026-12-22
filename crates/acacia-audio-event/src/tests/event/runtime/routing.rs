use super::*;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioBusId;
use acacia_audio_event_model::AudioEvent;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_voice::voice::modulation::Modulator;
use acacia_audio_voice::voice::modulation::ModulatorSource;
use acacia_audio_voice::voice::routing::VoiceSend;

fn harness(capacity: usize) -> Harness {
    let config = AudioMixerSettings {
        buses: vec![
            AudioBusConfig {
                name: "Dry".into(),
                id: Some(41),
                volume_db: -80.0,
                ..Default::default()
            },
            AudioBusConfig {
                name: "Return".into(),
                id: Some(9),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut h = Harness::with_config(config, capacity);
    h.clip("tone", 48_000);
    h
}

fn send(level: f32) -> VoiceSend {
    VoiceSend {
        bus: AudioBusId(9),
        level,
        tap: AudioSendTap::PreFader,
    }
}

fn event() -> AudioEvent {
    let mut definition = definition(Instrument::Single { clip: "tone".into() });
    definition.bus = "Dry".into();
    definition.sends = vec![send(0.5)];
    definition
}

fn assert_level(output: &[f32], level: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * level;
    assert!(
        output.iter().all(|sample| (sample - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

#[test]
fn authored_sends_start_atomically_with_modulation_and_live_edits_survive_restart() {
    let mut h = harness(1);
    let mut definition = event();
    definition.modulators = vec![Modulator::send(
        AudioBusId(9),
        AudioSendTap::PreFader,
        ModulatorSource::Random {
            min: 0.5,
            max: 0.5,
            rate_hz: 0.0,
            seed: 0,
        },
    )];
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), 0.25);
    h.events
        .set_send(id, AudioBusId(9), 0.25, AudioSendTap::PreFader)
        .unwrap();
    h.tick();
    assert_level(&h.render(8), 0.125);
    h.events.stop(id, AudioFade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), 0.125);
    h.events.remove_send(id, AudioBusId(9), AudioSendTap::PreFader).unwrap();
    h.tick();
    assert_level(&h.render(8), 0.0);
    assert_eq!(
        h.events.send_level(id, AudioBusId(9), AudioSendTap::PreFader).unwrap(),
        0.0
    );
}

#[test]
fn queue_pressure_retries_every_event_voice_route_without_losing_accepted_edits() {
    let mut h = harness(1);
    let mut definition = event();
    definition.instrument = Instrument::Scatterer {
        clips: vec!["tone".into()],
        interval_seconds: (0.0, 0.0),
        spread: 0.0,
        count: 2,
    };
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 0.5);
    h.tick();
    assert_level(&h.render(1), 1.0);
    h.events
        .set_send(id, AudioBusId(9), 0.25, AudioSendTap::PreFader)
        .unwrap();
    h.events
        .set_send(id, AudioBusId(9), 0.5, AudioSendTap::PostFader)
        .unwrap();
    for level in [0.75, 1.25, 1.0, 1.5] {
        h.tick();
        assert_eq!(h.receiver.len(), 1);
        assert_level(&h.render(1), level);
    }
    h.tick();
    assert!(h.receiver.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.events.remove_send(id, AudioBusId(9), AudioSendTap::PreFader).unwrap();
    for level in [1.25, 1.0] {
        h.tick();
        assert_level(&h.render(1), level);
    }
}

#[test]
fn replacing_full_send_sets_removes_stale_routes_before_admitting_new_ones() {
    let mut config = AudioMixerSettings::default();
    config.buses.push(AudioBusConfig {
        name: "Dry".into(),
        id: Some(41),
        volume_db: -80.0,
        ..Default::default()
    });
    config.buses.extend((100..109).map(|bus| AudioBusConfig {
        name: bus.to_string(),
        id: Some(bus),
        ..Default::default()
    }));
    let mut h = Harness::with_config(config, 1);
    h.clip("tone", 48_000);
    let mut definition = event();
    definition.sends = (100..108)
        .map(|bus| VoiceSend {
            bus: AudioBusId(bus),
            level: 0.5,
            tap: AudioSendTap::PostFader,
        })
        .collect();
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 4.0);
    assert!(
        h.events
            .set_send(id, AudioBusId(108), 0.5, AudioSendTap::PostFader)
            .is_err()
    );
    assert!(
        h.events
            .set_send(id, AudioBusId(100), f32::NAN, AudioSendTap::PostFader)
            .is_err()
    );
    assert!(
        h.events
            .set_send(id, AudioBusId(100), -1.0, AudioSendTap::PostFader)
            .is_err()
    );
    assert_eq!(
        h.events
            .send_level(id, AudioBusId(100), AudioSendTap::PostFader)
            .unwrap(),
        0.5
    );
    h.events
        .remove_send(id, AudioBusId(100), AudioSendTap::PostFader)
        .unwrap();
    h.events
        .set_send(id, AudioBusId(108), 0.5, AudioSendTap::PostFader)
        .unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(1), 3.5);
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(1), 4.0);
    h.tick();
    assert!(h.receiver.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.events.release(id).unwrap();
    assert!(
        h.events
            .send_level(id, AudioBusId(100), AudioSendTap::PostFader)
            .is_err()
    );
    assert!(
        h.events
            .remove_send(id, AudioBusId(100), AudioSendTap::PostFader)
            .is_err()
    );
    let mut invalid = event();
    invalid.sends = vec![send(0.5); 9];
    assert!(invalid.validate().is_err());
    invalid.sends = vec![send(f32::INFINITY)];
    assert!(invalid.validate().is_err());
}
