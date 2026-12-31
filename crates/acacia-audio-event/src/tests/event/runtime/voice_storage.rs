use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::state::options::AudioPlayOptions;

#[test]
fn event_voice_admission_refuses_without_playing_and_queue_retry_releases_preparation() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let clip = h.clips["tone"].get().unwrap();
    h.audio.play(clip.as_ref(), &AudioPlayOptions::default()).unwrap();
    h.render(1);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Single { clip: "tone".into() })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    memory.set_limit(Some(AudioMemoryCategory::Dsp), dsp).unwrap();
    h.tick();
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_some());
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    assert!(h.receiver.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.audio.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
    h.tick();
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    h.render(1);
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().voices.len(), 1);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    assert!(memory.usage(None).reserved_bytes >= baseline + 2 * size_of::<crate::event::instance::EventVoice>() as u64);
    drop(h);
    drop(clip);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn loading_layers_keep_their_handle_storage_admitted_until_stopped() {
    let mut h = Harness::new(8);
    h.clip("ready", 480);
    let loading = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&loading);
    h.clips.insert("loading".into(), loading);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Layered {
            layers: vec![
                EventLayer {
                    clip: "ready".into(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                },
                EventLayer {
                    clip: "loading".into(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                },
            ],
        })))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    h.tick();
    let pending = memory.usage(None).reserved_bytes;
    assert_eq!(pending - baseline, 2 * size_of::<Handle<AudioClip>>() as u64);
    assert_eq!(h.events.instance(id).unwrap().pending_layers.len(), 2);
    assert!(h.events.instance(id).unwrap().voices.is_empty());
    assert!(h.receiver.is_empty());
    memory.set_limit(None, pending).unwrap();
    h.tick();
    assert_eq!(memory.usage(None).reserved_bytes, pending);
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert!(h.events.instance(id).unwrap().pending_layers.is_empty());
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn a_layered_event_of_clips_alone_keeps_only_its_voice_storage() {
    let mut h = Harness::new(8);
    h.clip("short", 48);
    h.clip("long", 192);
    let layer = |clip: &str| EventLayer {
        clip: clip.into(),
        volume: 1.0,
        playback_rate: 1.0,
        ..Default::default()
    };
    let memory = h.audio.memory();
    let mut held = Vec::new();
    for instrument in [
        Instrument::Single { clip: "long".into() },
        Instrument::Layered {
            layers: vec![layer("short"), layer("long")],
        },
    ] {
        let id = h.events.create(Arc::new(definition(instrument))).unwrap();
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        h.render(256);
        h.tick();
        assert_eq!(h.events.state(id), EventState::Stopped);
        let before = memory.usage(None).reserved_bytes;
        h.events.release(id).unwrap();
        held.push(before - memory.usage(None).reserved_bytes);
    }
    assert_eq!(held[0], 2 * size_of::<crate::event::instance::EventVoice>() as u64);
    assert_eq!(held[1], held[0], "no room for layer children without an event layer");
}

#[test]
fn transition_retirement_storage_is_ready_before_playback_acceptance() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let mut data = definition(Instrument::Single { clip: "tone".into() });
    data.timeline.markers.push(Marker {
        name: "next".into(),
        position_seconds: 0.25,
    });
    data.timeline.transitions.push(EventTransition {
        name: "jump".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "next".into(),
            offset_seconds: 0.0,
        },
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::Immediate,
        fade: AudioFade::linear(0.05),
        late_policy: AudioTransitionLatePolicy::WaitForReady,
    });
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(16);
    h.tick();
    let original = h.events.instance(id).unwrap().voices[0].id;
    h.events.trigger_transition(id, "jump", None).unwrap();
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    h.audio.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
    h.tick();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    let instance = h.events.instance(id).unwrap();
    assert_eq!(instance.voices[0].id, original);
    assert!(instance.transition.as_ref().unwrap().start.is_none());
    assert!(instance.error().is_none());
    h.render(1);
    h.tick();
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .start
            .is_some()
    );
    let usage = memory.usage(Some(AudioMemoryCategory::Dsp));
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), usage.reserved_bytes)
        .unwrap();
    h.render(64);
    h.tick();
    assert_eq!(h.events.instance(id).unwrap().retiring.len(), 1);
    assert_eq!(
        memory.usage(Some(AudioMemoryCategory::Dsp)).rejected_allocations,
        usage.rejected_allocations
    );
    h.render(3000);
    h.tick();
    assert!(h.events.instance(id).unwrap().retiring.is_empty());
    assert!(h.events.instance(id).unwrap().error().is_none());
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
