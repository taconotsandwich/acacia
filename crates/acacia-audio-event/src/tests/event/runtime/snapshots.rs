use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

#[path = "snapshots/musical.rs"]
mod musical;
#[path = "snapshots/owners.rs"]
mod owners;

fn asset(h: &mut Harness, path: &str, fade_in: f32, fade_out: f32) -> AudioSnapshot {
    let data = AudioSnapshot {
        name: "duck".into(),
        priority: 1,
        bus_volumes: vec![("Master".into(), -12.0)],
        effect_params: vec![],
        fade_in_seconds: fade_in,
        fade_out_seconds: fade_out,
    };
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, data.clone());
    h.snapshots.insert(path.into(), handle);
    data
}

fn begin(h: &mut Harness, duration: Option<f32>) -> AudioEventId {
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Snapshot {
            snapshot: "duck.acaciadata".into(),
            duration_seconds: duration,
        })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

fn tone(h: &mut Harness) {
    h.clip("tone", 96_000);
    h.audio
        .play(&h.clips["tone"].get().unwrap(), &AudioPlayOptions::default())
        .unwrap();
    h.render(1);
}

fn level(output: &[f32], db: f32) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * 10.0_f32.powf(db / 20.0);
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{output:?} != {expected}"
    );
}

#[test]
fn snapshot_event_holds_shared_mix_until_last_owner_releases() {
    let mut h = Harness::new(8);
    asset(&mut h, "duck.acaciadata", 0.0, 0.01);
    tone(&mut h);
    let first = begin(&mut h, None);
    let second = begin(&mut h, None);
    h.tick();
    level(&h.render(8), -12.0);
    h.events.key_off(first).unwrap();
    h.tick();
    assert_eq!(h.events.state(first), EventState::Stopping);
    assert_eq!(h.events.state(second), EventState::Sustaining);
    level(&h.render(8), -12.0);
    h.events.key_off(second).unwrap();
    h.tick();
    assert_eq!(h.events.state(second), EventState::Stopping);
    let ramp = h.render(480);
    assert!(ramp[0] < ramp[ramp.len() - 1]);
    h.tick();
    assert_eq!(h.events.state(second), EventState::Stopped);
    assert_eq!(h.events.state(first), EventState::Stopped);
    assert!(!h.mixer.snapshot_active("duck"));
    level(&h.render(8), 0.0);
    h.events.start(first, Quantization::Immediate).unwrap();
    h.tick();
    level(&h.render(8), -12.0);
    h.events.stop(first, AudioFade::IMMEDIATE).unwrap();
    h.events.release(first).unwrap();
    h.tick();
    assert!(h.events.instance(first).is_none());
    level(&h.render(8), 0.0);
}

#[test]
fn manual_activation_and_event_ownership_do_not_cancel_each_other() {
    let mut h = Harness::new(8);
    let data = asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    h.mixer.register_snapshot(&data).unwrap();
    h.mixer.activate_snapshot("duck", AudioFade::IMMEDIATE).unwrap();
    tone(&mut h);
    let first = begin(&mut h, None);
    h.tick();
    h.events.stop(first, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    level(&h.render(8), -12.0);
    h.events.start(first, Quantization::Immediate).unwrap();
    h.tick();
    h.mixer.deactivate_snapshot("duck", AudioFade::IMMEDIATE).unwrap();
    h.tick();
    level(&h.render(8), -12.0);
    h.events.stop(first, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    level(&h.render(8), 0.0);
}

#[test]
fn snapshot_duration_freezes_while_paused_and_finishes_after_fade() {
    let mut h = Harness::new(8);
    asset(&mut h, "duck.acaciadata", 0.0, 0.01);
    let id = begin(&mut h, Some(0.02));
    h.tick();
    h.render(480);
    h.tick();
    h.events.pause(id).unwrap();
    h.tick();
    h.render(4_800);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.01).abs() < 1e-8);
    assert!(h.mixer.snapshot_active("duck"));
    h.events.resume(id).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopping);
    h.render(480);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(!h.mixer.snapshot_active("duck"));
}

#[test]
fn snapshot_quantizes_bus_ramp_and_cancels_before_scheduled_start() {
    for cancel in [false, true] {
        let mut h = Harness::new(8);
        asset(&mut h, "duck.acaciadata", 0.0, 0.1);
        tone(&mut h);
        let id = h
            .events
            .create(Arc::new(definition(Instrument::Snapshot {
                snapshot: "duck.acaciadata".into(),
                duration_seconds: None,
            })))
            .unwrap();
        h.events.start(id, Quantization::NextBeat).unwrap();
        h.tick();
        assert_eq!(h.events.state(id), EventState::Playing);
        if cancel {
            h.events.stop(id, AudioFade::linear(0.1)).unwrap();
            h.tick();
            assert_eq!(h.events.state(id), EventState::Stopped);
        }
        let output = h.render(24_010);
        level(&output[..23_999 * 2], 0.0);
        level(&output[23_999 * 2..], if cancel { 0.0 } else { -12.0 });
    }
}

#[test]
fn snapshot_queue_backpressure_retries_activation_and_release_without_leaking() {
    let mut h = Harness::new(1);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let id = begin(&mut h, None);
    h.mixer
        .set_bus_volume(AudioBusId(0), 0.5, AudioFade::IMMEDIATE)
        .unwrap();
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.render(1);
    h.tick();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopping);
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    h.render(1);
    assert!(!h.mixer.snapshot_active("duck"));
    assert_eq!(h.engine.graph.buses[0].snapshot.gain_at(0), 1.0);
}

#[test]
fn pending_snapshot_can_be_cancelled_and_invalid_assets_report_errors() {
    let mut h = Harness::new(8);
    let pending = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    h.snapshots.insert("duck.acaciadata".into(), pending.clone());
    let id = begin(&mut h, None);
    h.tick();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(!h.mixer.snapshot_active("duck"));
    h.snapshots.clear();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .error()
            .unwrap()
            .contains("duck.acaciadata")
    );
    let mut data = asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    data.bus_volumes[0].0 = "missing".into();
    acacia_loader::engine::handle_set_loaded(&pending, data);
    h.snapshots.insert("duck.acaciadata".into(), pending);
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.tick();
    assert!(h.events.instance(id).unwrap().error().unwrap().contains("missing"));
    assert!(!h.mixer.snapshot_active("duck"));
}

#[test]
fn conflicting_snapshot_asset_does_not_replace_an_existing_owner() {
    let mut h = Harness::new(8);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let first = begin(&mut h, None);
    h.tick();
    let mut conflict = asset(&mut h, "conflict", 0.0, 0.0);
    conflict.bus_volumes[0].1 = -24.0;
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, conflict);
    h.snapshots.insert("duck.acaciadata".into(), handle);
    let second = begin(&mut h, None);
    h.tick();
    h.tick();
    assert_eq!(h.events.state(second), EventState::Stopped);
    assert!(h.events.instance(second).unwrap().error().is_some());
    assert_eq!(h.events.state(first), EventState::Sustaining);
    level(&h.render(8), -12.0);
    h.events.stop(first, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    level(&h.render(8), 0.0);
}

#[test]
fn snapshot_assets_roundtrip_validate_references_and_work_as_nested_children() {
    let mut data = definition(Instrument::Snapshot {
        snapshot: "duck.acaciadata".into(),
        duration_seconds: None,
    });
    let roundtrip = AudioEventDefinition::from_value(acacia_binary::to_value(&data).unwrap()).unwrap();
    assert_eq!(data, roundtrip);
    assert_eq!(
        data.asset_references_mut()
            .into_iter()
            .map(|path| path.clone())
            .collect::<Vec<_>>(),
        vec!["duck.acaciadata"]
    );
    for duration in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert!(
            Instrument::Snapshot {
                snapshot: "s".into(),
                duration_seconds: Some(duration)
            }
            .validate()
            .is_err()
        );
    }
    let mut h = Harness::new(8);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    h.definitions.insert("snapshot-event".into(), handle);
    let parent = h
        .events
        .create(Arc::new(definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "snapshot-event".into(),
            parameters: Default::default(),
        })))
        .unwrap();
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(parent).unwrap().unwrap();
    assert!(h.mixer.snapshot_active("duck"));
    assert!(h.events.set_timeline_position(parent, 1.0).is_err());
    h.events.key_off(parent).unwrap();
    h.tick();
    assert_eq!(h.events.state(parent), EventState::Stopped);
    assert!(h.events.instance(child).is_none());
    assert!(!h.mixer.snapshot_active("duck"));
}
