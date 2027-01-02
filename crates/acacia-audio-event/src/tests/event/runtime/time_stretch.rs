use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality;

fn single() -> AudioEventDefinition {
    definition(Instrument::Single { clip: "tone".into() })
}

#[test]
fn authored_processing_round_trips_and_drives_source_time_and_markers() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let mut data = single();
    data.time_stretch = AudioTimeStretchOptions::default()
        .with_tempo(0.5)
        .with_transpose_semitones(7.0)
        .with_quality(AudioTimeStretchQuality::LowLatency);
    data.timeline.markers.push(Marker {
        name: "cue".into(),
        position_seconds: 0.02,
    });
    let data = AudioEventDefinition::from_value(acacia_binary::to_value(&data).unwrap()).unwrap();
    let expected = data.time_stretch;
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let voice = h.events.instance(id).unwrap().voices[0].id;
    assert_eq!(h.audio.time_stretch(voice).unwrap(), expected);
    h.render(960);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.01).abs() < 1.0 / 48_000.0);
    assert!(
        !h.events
            .drain_notices()
            .any(|notice| matches!(notice, PendingNotice::Marker(_)))
    );
    h.render(1440);
    h.tick();
    let markers: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            PendingNotice::Marker(AudioMarkerNotice {
                index: marker,
                dsp_sample,
                ..
            }) => Some((marker, dsp_sample)),
            _ => None,
        })
        .collect();
    assert_eq!(markers.len(), 1);
    assert_eq!(markers[0].0, 0);
    assert!(markers[0].1.abs_diff(1920) <= 2, "{markers:?}");
}

#[test]
fn live_processing_retries_without_advancing_voice_cache_on_queue_failure() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(single())).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let voice = h.events.instance(id).unwrap().voices[0].id;
    h.events.set_tempo(id, 0.75).unwrap();
    h.events.set_transpose_semitones(id, -5.0).unwrap();
    h.tick();
    assert_eq!(h.audio.time_stretch(voice).unwrap(), AudioTimeStretchOptions::default());
    assert_eq!(
        h.events.instance(id).unwrap().voices[0].time_stretch,
        AudioTimeStretchOptions::default()
    );
    h.render(64);
    h.tick();
    let expected = h.events.instance(id).unwrap().time_stretch();
    assert_eq!(h.audio.time_stretch(voice).unwrap(), expected);
    assert_eq!(h.events.instance(id).unwrap().voices[0].time_stretch, expected);
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.render(64);
    h.events.pause(id).unwrap();
    h.tick();
    h.render(64);
    h.events.set_tempo(id, 1.5).unwrap();
    h.tick();
    assert_eq!(h.audio.time_stretch(voice).unwrap().tempo, 1.5);
    assert!(h.render(64).iter().all(|sample| *sample == 0.0));
}

#[test]
fn nested_processing_composes_before_start_and_live_without_changing_leaf_quality() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let mut leaf = single();
    leaf.time_stretch = AudioTimeStretchOptions::default()
        .with_tempo(0.5)
        .with_transpose_semitones(5.0)
        .with_quality(AudioTimeStretchQuality::LowLatency);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(leaf));
    h.definitions.insert("leaf".into(), handle);
    let mut parent = definition(Instrument::Nested {
        inherit_bus: false,
        inherit_parameters: false,
        event: "leaf".into(),
        parameters: Default::default(),
    });
    parent.time_stretch.tempo = 1.5;
    parent.time_stretch.transpose_semitones = -2.0;
    let root = h.events.create(Arc::new(parent)).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    let voice = h.events.instance(child).unwrap().voices[0].id;
    assert_eq!(
        h.audio.time_stretch(voice).unwrap(),
        AudioTimeStretchOptions::default()
            .with_tempo(0.75)
            .with_transpose_semitones(3.0)
            .with_quality(AudioTimeStretchQuality::LowLatency)
    );
    h.render(64);
    h.events.set_tempo(root, 0.25).unwrap();
    h.events.set_transpose_semitones(root, 24.0).unwrap();
    h.tick();
    assert_eq!(
        h.audio.time_stretch(voice).unwrap(),
        AudioTimeStretchOptions::default()
            .with_tempo(0.25)
            .with_transpose_semitones(24.0)
            .with_quality(AudioTimeStretchQuality::LowLatency)
    );
    assert_eq!(h.events.instance(child).unwrap().time_stretch().tempo, 0.5);
}

#[test]
fn layered_start_and_seek_scale_source_offsets_but_keep_output_timeline() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let mut data = definition(Instrument::Layered {
        layers: vec![EventLayer {
            clip: "tone".into(),
            volume: 1.0,
            playback_rate: 0.5,
            ..Default::default()
        }],
    });
    data.time_stretch.tempo = 0.5;
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.set_timeline_position(id, 0.4).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    let voice = h.events.instance(id).unwrap().voices[0].id;
    let position = h.audio.voice_monitor(voice).unwrap().position_seconds();
    assert!((position - 0.1025).abs() < 2.0 / 48_000.0, "{position}");
    assert!((h.events.timeline_position(id) - 0.41).abs() < 1e-6);
    h.events.set_timeline_position(id, 0.8).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    let voice = h.events.instance(id).unwrap().voices[0].id;
    let position = h.audio.voice_monitor(voice).unwrap().position_seconds();
    assert!((0.2..0.203).contains(&position), "{position}");
    assert!((0.8..0.811).contains(&h.events.timeline_position(id)));
    assert_eq!(h.audio.time_stretch(voice).unwrap().tempo, 0.5);
    assert!(h.events.instance(id).unwrap().error().is_none());
}

#[test]
fn invalid_processing_and_live_quality_changes_preserve_event_controls() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let id = h.events.create(Arc::new(single())).unwrap();
    h.events
        .set_time_stretch(
            id,
            AudioTimeStretchOptions::default().with_quality(AudioTimeStretchQuality::LowLatency),
        )
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    assert!(
        h.events
            .set_time_stretch(id, AudioTimeStretchOptions::default())
            .is_err()
    );
    for tempo in [0.0, 4.1, f32::NAN, f32::INFINITY] {
        assert!(h.events.set_tempo(id, tempo).is_err());
    }
    assert!(h.events.set_transpose_semitones(id, 25.0).is_err());
    assert_eq!(
        h.events.instance(id).unwrap().time_stretch().quality,
        AudioTimeStretchQuality::LowLatency
    );
    assert_eq!(h.events.instance(id).unwrap().time_stretch().tempo, 1.0);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.events
        .set_time_stretch(id, AudioTimeStretchOptions::default())
        .unwrap();
    h.events.release(id).unwrap();
    assert!(h.events.set_tempo(id, 2.0).is_err());
    for instrument in [
        Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "leaf".into(),
            parameters: Default::default(),
        },
        Instrument::Command {
            command: acacia_audio_event_model::EventCommand::StartEvent {
                event: "leaf".into(),
                parameters: Default::default(),
            },
        },
    ] {
        let mut data = definition(instrument);
        data.time_stretch.quality = AudioTimeStretchQuality::HighQuality;
        assert!(data.validate().is_err());
    }
}
