use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::Instrument;

fn playing(
    capacity: usize,
) -> (
    Harness,
    AudioEventId,
    acacia_audio_voice::voice::modulation::AudioModulation,
) {
    let mut h = Harness::new(capacity);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(event(vec![envelope(0.001, 0.001)]))).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(24);
    let handle = h.events.modulator_handle(id, 0).unwrap().unwrap();
    (h, id, handle)
}

#[test]
fn event_modulator_controls_preserve_order_when_delivery_retries() {
    for restart_last in [false, true] {
        let (mut h, id, handle) = playing(1);
        h.audio.set_paused(false).unwrap();
        if restart_last {
            h.events.release_modulator(handle).unwrap();
            h.events.restart_modulator(handle).unwrap();
        } else {
            h.events.restart_modulator(handle).unwrap();
            h.events.release_modulator(handle).unwrap();
        }
        h.tick();
        assert_level(&h.render(1), 0.5);
        h.tick();
        assert_eq!(h.receiver.len(), 1);
        let output = h.render(25);
        assert_level(&output[..2], 0.0);
        assert_level(&output[48..], if restart_last { 0.5 } else { 0.0 });
        assert_eq!(h.events.modulator_handle(id, 0).unwrap(), Some(handle));
        h.tick();
        assert!(h.receiver.is_empty());
    }
}

#[test]
fn event_modulator_release_does_not_gate_future_voice_starts() {
    let (mut h, id, handle) = playing(8);
    h.events.release_modulator(handle).unwrap();
    h.tick();
    let output = h.render(49);
    assert_level(&output[..2], 0.5);
    assert_level(&output[96..], 0.0);
    h.events.stop(id, AudioFade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let output = h.render(49);
    assert_level(&output[..2], 0.0);
    assert_level(&output[96..], 1.0);
    assert_eq!(h.events.modulator_handle(id, 0).unwrap(), Some(handle));
}

#[test]
fn event_modulator_replacement_and_pending_controls_are_one_queue_transaction() {
    let (mut h, id, old) = playing(1);
    let next = h
        .events
        .set_modulator(id, 0, Some(envelope(0.001, 0.001)))
        .unwrap()
        .unwrap();
    h.events.restart_modulator(next).unwrap();
    h.events.release_modulator(next).unwrap();
    assert!(h.events.restart_modulator(old).is_err());
    assert!(h.events.release_modulator(old).is_err());
    h.tick();
    assert_eq!(h.receiver.len(), 1);
    assert_level(&h.render(49), 0.0);
    h.tick();
    assert!(h.receiver.is_empty());
    h.events.restart_modulator(next).unwrap();
    h.tick();
    assert_level(&h.render(49)[96..], 1.0);
}

#[test]
fn event_key_off_and_modulator_restart_respect_call_order() {
    for restart_last in [false, true] {
        let (mut h, id, handle) = playing(8);
        if restart_last {
            h.events.key_off(id).unwrap();
            h.events.restart_modulator(handle).unwrap();
        } else {
            h.events.restart_modulator(handle).unwrap();
            h.events.key_off(id).unwrap();
        }
        h.tick();
        let output = h.render(25);
        assert_level(&output[..2], 0.0);
        assert_level(&output[48..], if restart_last { 0.5 } else { 0.0 });
    }
}

#[test]
fn nested_parent_key_off_releases_a_retriggered_child_without_repeating_each_tick() {
    let mut h = Harness::new(8);
    h.clip("tone", 48_000);
    let asset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&asset);
    assert!(acacia_loader::engine::handle_set_loaded(
        &asset,
        event(vec![envelope(0.001, 0.001)])
    ));
    h.definitions.insert("child".into(), asset);
    let parent = h
        .events
        .create(Arc::new(definition(Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "child".into(),
            parameters: Default::default(),
        })))
        .unwrap();
    h.events.start(parent, Quantization::Immediate).unwrap();
    h.tick();
    h.render(24);
    let child = h.events.child(parent).unwrap().unwrap();
    let handle = h.events.modulator_handle(child, 0).unwrap().unwrap();
    h.events.key_off(parent).unwrap();
    h.events.restart_modulator(handle).unwrap();
    h.tick();
    assert_level(&h.render(25)[48..], 0.5);
    h.tick();
    assert_level(&h.render(24)[46..], 1.0);
    h.events.key_off(parent).unwrap();
    h.tick();
    assert_level(&h.render(49)[96..], 0.0);
}
