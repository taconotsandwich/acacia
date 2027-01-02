use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioEventId;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;

fn quantized(h: &mut Harness) -> AudioEventId {
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Snapshot {
            snapshot: "duck.acaciadata".into(),
            duration_seconds: None,
        })))
        .unwrap();
    h.events.start(id, Quantization::NextTick).unwrap();
    h.tick();
    id
}

#[test]
fn musical_snapshot_attack_moves_with_tempo_and_freezes_at_its_first_rendered_sample() {
    let mut h = Harness::new(16);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let id = quantized(&mut h);
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(1.0 / 480.0);
    let offset = (at - 1) as usize * 2;
    let output = h.render(120);
    level(&output[..offset], 0.0);
    level(&output[offset..], -12.0);
    h.beat.set_bpm(240.0).unwrap();
    h.render(1);
    assert_eq!(
        h.events
            .instance(id)
            .unwrap()
            .start_at
            .as_ref()
            .unwrap()
            .deadline_sample(),
        at
    );
    h.tick();
    assert!((h.events.timeline_position(id) - (122 - at) as f64 / 48_000.0).abs() < 1e-9);
}

#[test]
fn changing_intensity_before_the_boundary_keeps_its_musical_schedule() {
    let mut h = Harness::new(16);
    asset(&mut h, "duck.acaciadata", 0.1, 0.0);
    tone(&mut h);
    let id = quantized(&mut h);
    h.events.set_snapshot_intensity(id, 0.5, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(1.0 / 480.0);
    let offset = (at - 1) as usize * 2;
    let output = h.render(120);
    level(&output[..offset], 0.0);
    level(&output[offset..], -6.0);
}

#[test]
fn cancelling_before_a_retimed_snapshot_start_keeps_the_bus_unaffected_and_releases_capacity() {
    let mut h = Harness::new(16);
    asset(&mut h, "duck.acaciadata", 0.0, 0.01);
    tone(&mut h);
    let id = quantized(&mut h);
    h.beat.set_bpm(60.0).unwrap();
    h.render(1);
    h.events.stop(id, AudioFade::linear(0.01)).unwrap();
    h.tick();
    level(&h.render(200), 0.0);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    let retained: Vec<_> = (0..4096)
        .map(|index| h.beat.schedule_beat(&h.audio, index as f64).unwrap())
        .collect();
    assert_eq!(retained.len(), 4096);
}

#[test]
fn covered_snapshot_ramps_also_freeze_when_their_boundary_is_rendered() {
    let mut h = Harness::new(16);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let id = quantized(&mut h);
    let covering = AudioSnapshot {
        name: "cover".into(),
        priority: 2,
        bus_volumes: vec![("Master".into(), -3.0)],
        effect_params: vec![],
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    };
    h.mixer.register_snapshot(&covering).unwrap();
    h.mixer.activate_snapshot("cover", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.beat.set_bpm(60.0).unwrap();
    let mut delayed = None;
    while let Ok(command) = h.receiver.try_recv() {
        if matches!(command, AudioCommand::UpdateMusicalDeadlines(_)) {
            delayed = Some(command);
        } else {
            h.engine.apply_command(command).unwrap();
        }
    }
    level(&h.render(60), -3.0);
    h.engine.apply_command(delayed.unwrap()).unwrap();
    h.mixer.deactivate_snapshot("cover", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    level(&h.render(1), -12.0);
    assert_eq!(
        h.events
            .instance(id)
            .unwrap()
            .start_at
            .as_ref()
            .unwrap()
            .deadline_sample(),
        50
    );
}

#[test]
fn musical_snapshot_render_and_retirement_do_not_allocate_or_free() {
    use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
    let mut h = Harness::new(16);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let id = quantized(&mut h);
    h.beat.set_bpm(240.0).unwrap();
    let mut output = [0.0; 128];
    let operations = measure_memory_operations(|| {
        while let Ok(command) = h.receiver.try_recv() {
            h.engine.apply_command(command).unwrap();
        }
        h.engine.render(&mut output, 64, 2, 48_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    h.engine.advance_clock(64);
    h.engine.drain_reclaims();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    let operations = measure_memory_operations(|| {
        while let Ok(command) = h.receiver.try_recv() {
            h.engine.apply_command(command).unwrap();
        }
        h.engine.render(&mut output, 64, 2, 48_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(h.engine.drain_reclaims() > 0);
}

#[test]
fn effect_only_snapshot_consumes_its_boundary_when_the_polled_override_is_applied() {
    let mut h = Harness::new(16);
    h.mixer
        .set_effect(AudioBusId::MASTER, 0, Some(&AudioEffectConfig::Gain { gain_db: 0.0 }))
        .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioSnapshot {
            name: "duck".into(),
            priority: 1,
            bus_volumes: vec![],
            effect_params: vec![("Master".into(), 0, 0, -12.0)],
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        },
    );
    h.snapshots.insert("duck.acaciadata".into(), handle);
    tone(&mut h);
    let id = quantized(&mut h);
    h.beat.set_bpm(60.0).unwrap();
    let delayed = h.receiver.try_recv().unwrap();
    assert!(matches!(delayed, AudioCommand::UpdateMusicalDeadlines(_)));
    h.render(60);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Sustaining);
    h.engine.apply_command(delayed).unwrap();
    h.render(1);
    assert_eq!(
        h.events
            .instance(id)
            .unwrap()
            .start_at
            .as_ref()
            .unwrap()
            .deadline_sample(),
        50
    );
    assert_eq!(
        h.engine.graph.buses[0].effects.slots[0]
            .as_ref()
            .unwrap()
            .effect()
            .param(0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(-12.0)
    );
}
