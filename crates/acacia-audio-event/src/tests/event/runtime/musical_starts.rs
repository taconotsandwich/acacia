use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::SelectionMode;

fn level(output: &[f32], amplitude: f32) {
    let expected = amplitude * std::f32::consts::FRAC_1_SQRT_2;
    let mismatch = output
        .iter()
        .enumerate()
        .find(|(_, value)| (*value - expected).abs() >= 1e-6);
    assert!(mismatch.is_none(), "expected {expected}, first mismatch {mismatch:?}");
}

fn start(h: &mut Harness, instrument: Instrument) -> AudioEventId {
    let mut data = definition(instrument);
    if !matches!(data.instrument, Instrument::Nested { .. }) {
        data.timeline.markers.push(Marker {
            name: "start".into(),
            position_seconds: 0.0,
        });
    }
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::NextTick).unwrap();
    h.tick();
    id
}

#[test]
fn quantized_single_and_multi_starts_move_and_report_the_rendered_marker_sample() {
    for instrument in [
        Instrument::Single { clip: "tone".into() },
        Instrument::Multi {
            clips: vec!["tone".into()],
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: None,
        },
    ] {
        let mut h = Harness::new(16);
        h.clip("tone", 256);
        h.render(1);
        let id = start(&mut h, instrument);
        h.beat.set_bpm(60.0).unwrap();
        let at = h.beat.sample_for_beat(1.0 / 480.0);
        assert!(at.abs_diff(99) <= 1);
        let offset = (at - 1) as usize * 2;
        let output = h.render(120);
        level(&output[..offset], 0.0);
        level(&output[offset..], 0.5);
        h.tick();
        assert!(h.events.drain_notices().any(|notice| notice
            == PendingNotice::Marker(AudioMarkerNotice {
                event: id,
                index: 0,
                dsp_sample: at
            })));
        assert!((h.events.timeline_position(id) - (121 - at) as f64 / 48_000.0).abs() < 1e-9);
    }
}

#[test]
fn all_layers_follow_one_grid_and_begin_together_after_a_tempo_edit() {
    let mut h = Harness::new(16);
    h.clip("tone", 256);
    h.render(1);
    let id = start(
        &mut h,
        Instrument::Layered {
            layers: vec![
                acacia_audio_event_model::EventLayer {
                    clip: "tone".into(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                },
                acacia_audio_event_model::EventLayer {
                    clip: "tone".into(),
                    volume: 0.5,
                    playback_rate: 1.0,
                    ..Default::default()
                },
            ],
        },
    );
    h.beat.set_bpm(240.0).unwrap();
    let output = h.render(40);
    level(&output[..48], 0.0);
    level(&output[48..], 0.75);
    h.tick();
    assert!(h.events.drain_notices().any(|notice| notice
        == PendingNotice::Marker(AudioMarkerNotice {
            event: id,
            index: 0,
            dsp_sample: 25
        })));
    assert!((h.events.timeline_position(id) - 16.0 / 48_000.0).abs() < 1e-9);
}

#[test]
fn scatterer_offsets_move_with_the_initial_grid_then_stay_anchored_after_start() {
    let mut h = Harness::new(16);
    h.clip("tone", 256);
    h.render(1);
    let id = start(
        &mut h,
        Instrument::Scatterer {
            clips: vec!["tone".into()],
            interval_seconds: (0.001, 0.001),
            spread: 0.0,
            count: 2,
        },
    );
    assert_eq!(h.events.instance(id).unwrap().spawned, 2);
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(1.0 / 480.0);
    assert!(at.abs_diff(99) <= 1);
    let offset = (at - 1) as usize * 2;
    let output = h.render(100);
    level(&output[..offset], 0.0);
    level(&output[offset..], 0.5);
    h.beat.set_bpm(240.0).unwrap();
    let offset = (at + 48 - 101) as usize * 2;
    let output = h.render(60);
    level(&output[..offset], 0.5);
    level(&output[offset..], 1.0);
    h.tick();
    assert!((h.events.timeline_position(id) - (161 - at) as f64 / 48_000.0).abs() < 1e-9);
}

#[test]
fn loading_selects_the_grid_when_ready_and_nested_children_follow_it() {
    let mut h = Harness::new(16);
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    h.clips.insert("tone".into(), clip.clone());
    let child = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&child);
    acacia_loader::engine::handle_set_loaded(
        &child,
        acacia_audio_event_model::AudioEvent::from(definition(Instrument::Single { clip: "tone".into() })),
    );
    h.definitions.insert("child".into(), child);
    h.render(1);
    let id = start(
        &mut h,
        Instrument::Nested {
            event: "child".into(),
            parameters: Default::default(),
            inherit_bus: true,
            inherit_parameters: true,
        },
    );
    assert!(h.receiver.is_empty());
    h.render(60);
    acacia_loader::engine::handle_set_loaded(
        &clip,
        AudioClip::buffered(vec![0.5; 256].into(), 48_000, 1, 256, 256.0 / 48_000.0),
    );
    h.tick();
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(2.0 / 480.0);
    assert!(at.abs_diff(139) <= 1);
    let offset = (at - 61) as usize * 2;
    let output = h.render(90);
    level(&output[..offset], 0.0);
    level(&output[offset..], 0.5);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Playing);
    assert!((h.events.timeline_position(id) - (151 - at) as f64 / 48_000.0).abs() < 1e-9);
}

#[test]
fn failed_admission_retries_the_grid_and_stopping_before_it_cancels_playback() {
    let mut h = Harness::new(1);
    h.clip("tone", 256);
    h.render(1);
    h.audio
        .try_send(AudioCommand::SetDspClockPause { paused: false })
        .unwrap();
    let id = start(&mut h, Instrument::Single { clip: "tone".into() });
    assert_eq!(h.events.instance(id).unwrap().spawned, 0);
    h.render(60);
    h.tick();
    h.render(1);
    h.beat.set_bpm(60.0).unwrap();
    h.render(1);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    level(&h.render(200), 0.0);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    let retained: Vec<_> = (0..4096)
        .map(|index| h.beat.schedule_beat(&h.audio, index as f64).unwrap())
        .collect();
    assert_eq!(retained.len(), 4096, "cancelled events release their pending position");
}
