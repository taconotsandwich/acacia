use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError, AudioEventId, AudioVoiceId};
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_event_model::{AudioEventDefinition, Instrument, StealingMode, Timeline};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::parameter::{AudioEventParameterFlags, AudioEventParameterInfo, ParameterKind};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ecs::World;
use acacia_inspection::{
    InspectionProviderFactory, InspectionRegistry, InspectionRequest, PlaySessionId, register_provider,
};
use std::sync::Arc;

use crate::*;

#[path = "live_update_graph.rs"]
mod graph;

fn audio_world(
    capacity: usize,
) -> (
    World,
    crossbeam_channel::Receiver<acacia_audio_mixer::command::AudioCommand>,
) {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(capacity);
    let audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut world = World::new();
    world.insert_resource(audio.into_audio());
    world.insert_resource(mixer);
    register_provider(&mut world, InspectionProviderFactory(audio_inspection_provider));
    (world, rx)
}

fn inspect_world(registry: &InspectionRegistry, session: PlaySessionId, world: &World) -> (u64, AudioInspection) {
    let reply = registry
        .answer_capture(
            Some(session),
            1,
            InspectionRequest {
                session,
                domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            world,
        )
        .expect("capture succeeds");
    assert_eq!(reply.records.len(), 1);
    decode_audio_inspection_record(&reply.records[0]).expect("decode snapshot")
}

fn command_world(
    registry: &InspectionRegistry,
    session: PlaySessionId,
    world: &mut World,
    payload: Vec<u8>,
) -> Result<(u64, AudioInspection, AudioLiveEditResult), String> {
    let reply = registry
        .answer_command(
            Some(session),
            2,
            InspectionRequest {
                session,
                domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                query: payload,
            },
            world,
        )
        .map_err(|unavailable| unavailable.to_string())?;
    decode_audio_command_records(&reply.records).map_err(|err| err.to_string())
}

#[test]
fn audio_inspection_provider_captures_when_paused_and_guards_runtime_and_queue_errors() {
    let session = PlaySessionId::fresh();
    let (mut world, rx) = audio_world(1);
    let registry = InspectionRegistry::from_world(&world);
    assert!(registry.domains().contains(&AUDIO_INSPECTION_DOMAIN));
    AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .set_paused(true)
        .unwrap();
    assert!(rx.try_recv().is_ok());
    assert!(rx.is_empty());

    let (runtime, paused_snapshot) = inspect_world(&registry, session, &world);
    assert_ne!(runtime, 0);
    assert!(paused_snapshot.paused);

    let edit = AudioLiveEdit::MasterVolume { volume: 0.25 };
    let stale_err = command_world(
        &registry,
        session,
        &mut world,
        encode_scoped_audio_edit(runtime + 1, &edit).unwrap(),
    )
    .unwrap_err();
    assert!(is_stale_audio_runtime_error(&stale_err), "{stale_err}");
    assert!(rx.is_empty());
    assert_eq!(AudioState::of(&world.resource::<Audio>()).master_volume(), 1.0);

    let (after_runtime, after_snapshot, result) = command_world(
        &registry,
        session,
        &mut world,
        encode_scoped_audio_edit(runtime, &edit).unwrap(),
    )
    .unwrap();
    assert_eq!(after_runtime, runtime);
    assert!(matches!(result, AudioLiveEditResult::Accepted));
    assert_eq!(after_snapshot.master_volume, 0.25);
    assert_eq!(AudioState::of(&world.resource::<Audio>()).master_volume(), 0.25);
    assert_eq!(rx.len(), 1);

    let queue_err = command_world(
        &registry,
        session,
        &mut world,
        encode_scoped_audio_edit(runtime, &AudioLiveEdit::MasterVolume { volume: 0.5 }).unwrap(),
    )
    .unwrap_err();
    assert!(queue_err.to_lowercase().contains("queue"), "{queue_err}");
    assert_eq!(AudioState::of(&world.resource::<Audio>()).master_volume(), 0.25);

    let (mut fresh_world, fresh_rx) = audio_world(1);
    let stale_fresh = command_world(
        &registry,
        session,
        &mut fresh_world,
        encode_scoped_audio_edit(runtime, &AudioLiveEdit::MasterVolume { volume: 0.1 }).unwrap(),
    )
    .unwrap_err();
    assert!(is_stale_audio_runtime_error(&stale_fresh), "{stale_fresh}");
    assert!(fresh_rx.is_empty());
    let (fresh_runtime, _) = inspect_world(&registry, session, &fresh_world);
    assert_ne!(fresh_runtime, runtime);

    // Direct AudioLiveEdit without explicit runtime scope applies cleanly.
    let (_, direct_snap, _) = command_world(
        &registry,
        session,
        &mut fresh_world,
        encode_audio_edit(&AudioLiveEdit::MasterVolume { volume: 0.6 }).unwrap(),
    )
    .unwrap();
    assert_eq!(direct_snap.master_volume, 0.6);
}

#[test]
fn live_update_uses_typed_effect_validation_and_rejects_stale_handles() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let handle = mixer
        .add_custom_effect(AudioBusId::MASTER, |_, _, _| {
            Box::new(crate::test_effect::TypedEffect::new())
        })
        .unwrap();
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    AudioLiveEdit::EffectParameter {
        effect: handle,
        index: 1,
        value: 99.into(),
    }
    .apply(&mut context)
    .unwrap();
    assert_eq!(
        context.mixer.effect_param(handle, 1),
        Some(AudioEffectParameterValue::Integer(4))
    );
    assert!(
        AudioLiveEdit::EffectParameter {
            effect: handle,
            index: 1,
            value: true.into()
        }
        .apply(&mut context)
        .is_err()
    );
    AudioLiveEdit::EffectParameter {
        effect: handle,
        index: 3,
        value: AudioEffectParameterValue::Data(vec![8, 9].into()),
    }
    .apply(&mut context)
    .unwrap();
    assert_eq!(
        context.mixer.effect_param(handle, 3),
        Some(AudioEffectParameterValue::Data(vec![8, 9].into()))
    );
    AudioLiveEdit::EffectRemove { effect: handle }
        .apply(&mut context)
        .unwrap();
    assert!(
        AudioLiveEdit::EffectBypass {
            effect: handle,
            bypass: true
        }
        .apply(&mut context)
        .is_err()
    );
    assert!(
        AudioLiveEdit::VoiceVolume {
            voice: AudioVoiceId::from_raw(999),
            volume: 0.5,
            fade: AudioFade::IMMEDIATE
        }
        .apply(&mut context)
        .is_err()
    );
    assert!(
        AudioLiveEdit::EventParameter {
            event: AudioEventId::from_raw(1),
            name: "x".into(),
            value: 1.0
        }
        .apply(&mut context)
        .is_err()
    );
    assert!(
        AudioLiveEdit::BusVolume {
            bus: AudioBusId::MASTER,
            volume: 0.5,
            fade: AudioFade {
                seconds: -1.0,
                shape: CurveShape::Linear
            }
        }
        .apply(&mut context)
        .is_err()
    );
}

#[test]
fn an_event_label_edit_selects_that_label_and_refuses_an_unknown_one() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut events = AudioEvents::new(&audio, 8, 42).unwrap();
    let id = events
        .create(Arc::new(AudioEventDefinition {
            listeners: None,
            time_stretch: Default::default(),
            concurrency: Vec::new(),
            effects: Vec::new(),
            sends: Vec::new(),
            modulators: Vec::new(),
            spatializer: None,
            name: "footstep".into(),
            bus: "Master".into(),
            priority: acacia_audio_core::AudioPriority::new(128),
            max_instances: 1,
            stealing: StealingMode::Oldest,
            instrument: Instrument::Programmer { name: "line".into() },
            parameters: vec![AudioEventParameterInfo {
                name: "surface".into(),
                kind: ParameterKind::Labeled {
                    labels: vec!["wood".into(), "stone".into()],
                    default: 0,
                },
                flags: AudioEventParameterFlags::empty(),
            }],
            automation: Vec::new(),
            timeline: Timeline::default(),
            fade_in: AudioFade::IMMEDIATE,
            fade_out: AudioFade::IMMEDIATE,
        }))
        .unwrap();
    assert_eq!(events.parameter_label(id, "surface"), Some("wood"));
    let label = |label: &str| AudioLiveEdit::EventLabel {
        event: id,
        name: "surface".into(),
        label: label.into(),
    };
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: Some(&mut events),
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    assert!(matches!(
        label("stone").apply(&mut context).unwrap(),
        AudioLiveEditResult::Accepted
    ));
    assert!(label("sand").apply(&mut context).is_err());
    assert_eq!(events.parameter_label(id, "surface"), Some("stone"));
}

#[derive(Default)]
struct Captures {
    running: bool,
    closed: u32,
}

impl AudioLiveCaptureHost for Captures {
    fn start(&mut self, audio: &AudioState) -> Result<(), AudioError> {
        audio.capture_commands(AudioCommandCaptureOptions::default())?;
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioError> {
        self.running = false;
        self.closed += 1;
        Ok(())
    }
}

fn capture_edit(operation: &str) -> AudioLiveEdit {
    serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": {"operation": operation},
    }))
    .unwrap()
}

#[test]
fn live_update_capture_edits_reach_the_host_of_a_game_that_keeps_captures() {
    let session = PlaySessionId::fresh();
    let (mut world, _rx) = audio_world(16);
    let registry = InspectionRegistry::from_world(&world);
    world.insert_resource(AudioLiveCaptureResource::new(Captures::default()));
    let (runtime, _) = inspect_world(&registry, session, &world);
    for operation in ["start_capture", "stop_capture"] {
        let (_, _, result) = command_world(
            &registry,
            session,
            &mut world,
            encode_scoped_audio_edit(runtime, &capture_edit(operation)).unwrap(),
        )
        .unwrap();
        assert!(
            matches!(result, AudioLiveEditResult::Accepted),
            "{operation}: {result:?}"
        );
    }
    let captures = world.remove_resource::<AudioLiveCaptureResource>().unwrap();
    drop(captures);
}

#[test]
fn live_update_capture_edits_are_refused_where_no_one_keeps_captures() {
    let session = PlaySessionId::fresh();
    let (mut world, _rx) = audio_world(16);
    let registry = InspectionRegistry::from_world(&world);
    let (runtime, _) = inspect_world(&registry, session, &world);
    for operation in ["start_capture", "stop_capture"] {
        let message = command_world(
            &registry,
            session,
            &mut world,
            encode_scoped_audio_edit(runtime, &capture_edit(operation)).unwrap(),
        )
        .unwrap_err();
        assert!(message.contains("keeps no captures"), "{message}");
    }
}
