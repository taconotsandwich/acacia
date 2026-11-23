use super::*;
use acacia_audio_core::BusId;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Instrument;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::config::BusConfig;
use acacia_audio_mixer::config::SendTap;
use acacia_audio_mixer::voice::modulation::Modulator;
use acacia_audio_mixer::voice::modulation::ModulatorSource;
use acacia_audio_mixer::voice::routing::VoiceSend;

fn harness(capacity: usize) -> Harness {
    let config = AudioConfig {
        buses: vec![
            BusConfig {
                name: "Dry".into(),
                id: Some(41),
                volume_db: -80.0,
                ..Default::default()
            },
            BusConfig {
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
        bus: BusId(9),
        level,
        tap: SendTap::PreFader,
    }
}

fn event() -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single {
        clip: "tone".into(),
    });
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
        BusId(9),
        SendTap::PreFader,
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
        .set_send(id, BusId(9), 0.25, SendTap::PreFader)
        .unwrap();
    h.tick();
    assert_level(&h.render(8), 0.125);
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(8), 0.125);
    h.events
        .remove_send(id, BusId(9), SendTap::PreFader)
        .unwrap();
    h.tick();
    assert_level(&h.render(8), 0.0);
    assert_eq!(
        h.events
            .send_level(id, BusId(9), SendTap::PreFader)
            .unwrap(),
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
        .set_send(id, BusId(9), 0.25, SendTap::PreFader)
        .unwrap();
    h.events
        .set_send(id, BusId(9), 0.5, SendTap::PostFader)
        .unwrap();
    for level in [0.75, 1.25, 1.0, 1.5] {
        h.tick();
        assert_eq!(h.receiver.len(), 1);
        assert_level(&h.render(1), level);
    }
    h.tick();
    assert!(h.receiver.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.events
        .remove_send(id, BusId(9), SendTap::PreFader)
        .unwrap();
    for level in [1.25, 1.0] {
        h.tick();
        assert_level(&h.render(1), level);
    }
}

#[test]
fn replacing_full_send_sets_removes_stale_routes_before_admitting_new_ones() {
    let mut config = AudioConfig::default();
    config.buses.push(BusConfig {
        name: "Dry".into(),
        id: Some(41),
        volume_db: -80.0,
        ..Default::default()
    });
    config.buses.extend((100..109).map(|bus| BusConfig {
        name: bus.to_string(),
        id: Some(bus),
        ..Default::default()
    }));
    let mut h = Harness::with_config(config, 1);
    h.clip("tone", 48_000);
    let mut definition = event();
    definition.sends = (100..108)
        .map(|bus| VoiceSend {
            bus: BusId(bus),
            level: 0.5,
            tap: SendTap::PostFader,
        })
        .collect();
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    assert_level(&h.render(1), 4.0);
    assert!(
        h.events
            .set_send(id, BusId(108), 0.5, SendTap::PostFader)
            .is_err()
    );
    assert!(
        h.events
            .set_send(id, BusId(100), f32::NAN, SendTap::PostFader)
            .is_err()
    );
    assert!(
        h.events
            .set_send(id, BusId(100), -1.0, SendTap::PostFader)
            .is_err()
    );
    assert_eq!(
        h.events
            .send_level(id, BusId(100), SendTap::PostFader)
            .unwrap(),
        0.5
    );
    h.events
        .remove_send(id, BusId(100), SendTap::PostFader)
        .unwrap();
    h.events
        .set_send(id, BusId(108), 0.5, SendTap::PostFader)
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
            .send_level(id, BusId(100), SendTap::PostFader)
            .is_err()
    );
    assert!(
        h.events
            .remove_send(id, BusId(100), SendTap::PostFader)
            .is_err()
    );
    let mut invalid = event();
    invalid.sends = vec![send(0.5); 9];
    assert!(invalid.validate().is_err());
    invalid.sends = vec![send(f32::INFINITY)];
    assert!(invalid.validate().is_err());
}
