use super::*;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_voice::voice::modulation::{AudioModulationCombination, AudioModulationTarget, AudioModulator};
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
        bus: AudioBusId::from_raw(9),
        level,
        tap: AudioSendTap::PreFader,
    }
}

fn event() -> AudioEventDefinition {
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
fn authored_sends_start_atomically_with_modulation_and_survive_restart() {
    let mut h = harness(1);
    let mut definition = event();
    definition.modulators = vec![AudioModulator::Random {
        min: 0.5,
        max: 0.5,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(9),
            tap: AudioSendTap::PreFader,
        },
        combination: AudioModulationCombination::Multiply,
    }];
    let id = h.events.create(Arc::new(definition)).unwrap();
    assert_eq!(
        h.events
            .send_level(id, AudioBusId::from_raw(9), AudioSendTap::PreFader)
            .unwrap(),
        0.5
    );
    assert_eq!(
        h.events
            .send_level(id, AudioBusId::from_raw(9), AudioSendTap::PostFader)
            .unwrap(),
        0.0
    );
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), 0.25);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(240);
    h.tick();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), 0.25);
    assert_eq!(
        h.events
            .send_level(id, AudioBusId::from_raw(9), AudioSendTap::PreFader)
            .unwrap(),
        0.5
    );
}

#[test]
fn authored_full_send_sets_render_and_reject_invalid_definitions_and_released_queries() {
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
            bus: AudioBusId::from_raw(bus),
            level: 0.5,
            tap: AudioSendTap::PostFader,
        })
        .collect();
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 4.0);
    assert_eq!(
        h.events
            .send_level(id, AudioBusId::from_raw(100), AudioSendTap::PostFader)
            .unwrap(),
        0.5
    );
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.events.release(id).unwrap();
    assert!(
        h.events
            .send_level(id, AudioBusId::from_raw(100), AudioSendTap::PostFader)
            .is_err()
    );
    let mut invalid = event();
    invalid.sends = vec![send(0.5); 9];
    assert!(invalid.validate().is_err());
    invalid.sends = vec![send(f32::INFINITY)];
    assert!(invalid.validate().is_err());
}
