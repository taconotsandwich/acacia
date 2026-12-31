use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioBusId;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::Validate;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::StealingMode;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

#[path = "commands/musical.rs"]
mod musical;

fn asset(h: &mut Harness, path: &str, data: AudioEventDefinition) -> Arc<AudioEventDefinition> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    let data = handle.get().unwrap();
    h.definitions.insert(path.into(), handle);
    Arc::clone(acacia_audio_event_model::engine::event_definition(&data))
}

fn command(action: EventCommand) -> AudioEventDefinition {
    let mut data = definition(Instrument::Command { command: action });
    data.name = "command".into();
    data.max_instances = 32;
    data
}

fn launch(event: &str) -> AudioEventDefinition {
    command(EventCommand::StartEvent {
        event: event.into(),
        parameters: Default::default(),
    })
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    id
}

fn launched(h: &Harness, path: &str) -> AudioEventId {
    *h.events
        .instances
        .iter()
        .find(|(_, instance)| instance.asset_reference() == path)
        .unwrap()
        .0
}

fn parameter(flags: AudioEventParameterFlags) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "gain".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        flags,
    }
}

#[test]
fn command_launch_survives_source_release_and_retires_at_playback_end() {
    let mut h = Harness::new(1);
    h.clip("tone", 480);
    asset(&mut h, "sound", definition(Instrument::Single { clip: "tone".into() }));
    let source = begin(&mut h, launch("sound"));
    h.events.release(source).unwrap();
    h.mixer
        .set_bus_volume(AudioBusId(0), 1.0, AudioFade::IMMEDIATE)
        .unwrap();
    h.tick();
    assert!(h.events.instance(source).is_none());
    let sound = launched(&h, "sound");
    assert!(h.events.instance(sound).unwrap().is_runtime_owned());
    assert_eq!(h.events.instance(sound).unwrap().parent(), None);
    assert!(h.events.release(sound).is_err());
    assert!(h.events.start(sound, Quantization::Immediate).is_err());
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
    h.render(1);
    h.tick();
    assert_eq!(launched(&h, "sound"), sound);
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    assert!(h.render(480).iter().any(|sample| *sample > 0.0));
    h.tick();
    assert!(h.events.instance(sound).is_none());
    assert_eq!(h.events.instances.len(), 0);
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
}

#[test]
fn command_target_selection_uses_asset_identity_and_updates_every_matching_instance() {
    let mut h = Harness::new(8);
    let mut data = definition(Instrument::Programmer { name: "pending".into() });
    data.parameters.push(parameter(AudioEventParameterFlags::empty()));
    let same_name = h.events.create(Arc::new(data.clone())).unwrap();
    let data = asset(&mut h, "target", data);
    let first = h.events.create(data.clone()).unwrap();
    let second = h.events.create(data).unwrap();
    for id in [same_name, first, second] {
        h.events.start(id, Quantization::Immediate).unwrap();
    }
    h.events.release(second).unwrap();
    begin(
        &mut h,
        command(EventCommand::SetParameter {
            event: "target".into(),
            parameter: "gain".into(),
            value: 0.25,
        }),
    );
    h.tick();
    assert_eq!(h.events.parameter(first, "gain"), Some(0.25));
    assert_eq!(h.events.parameter(second, "gain"), Some(0.25));
    assert_eq!(h.events.parameter(same_name, "gain"), Some(1.0));
    begin(
        &mut h,
        command(EventCommand::StopEvent {
            event: "target".into(),
            fade: AudioFade::IMMEDIATE,
        }),
    );
    h.tick();
    h.tick();
    assert_eq!(h.events.state(first), EventState::Stopped);
    assert!(h.events.instance(second).is_none());
    assert_eq!(h.events.state(same_name), EventState::Playing);
}

#[test]
fn global_commands_validate_before_mutation_and_local_launch_overrides_are_applied() {
    let mut h = Harness::new(8);
    let mut data = definition(Instrument::Programmer { name: "pending".into() });
    data.parameters.push(parameter(AudioEventParameterFlags::GLOBAL));
    let global = h.events.create(Arc::new(data)).unwrap();
    begin(
        &mut h,
        command(EventCommand::SetGlobalParameter {
            parameter: "gain".into(),
            value: 0.75,
        }),
    );
    h.tick();
    assert_eq!(h.events.parameter(global, "gain"), Some(0.75));
    let bad = begin(
        &mut h,
        command(EventCommand::SetGlobalParameter {
            parameter: "absent".into(),
            value: 0.1,
        }),
    );
    h.tick();
    h.tick();
    assert_eq!(h.events.state(bad), EventState::Stopped);
    assert!(h.events.instance(bad).unwrap().error().is_some());
    assert_eq!(h.events.parameter(global, "gain"), Some(0.75));
    let mut data = definition(Instrument::Programmer { name: "local".into() });
    data.parameters.push(parameter(AudioEventParameterFlags::empty()));
    asset(&mut h, "local", data);
    let id = begin(
        &mut h,
        command(EventCommand::StartEvent {
            event: "local".into(),
            parameters: [("gain".into(), 0.25)].into(),
        }),
    );
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.parameter(launched(&h, "local"), "gain"), Some(0.25));
}

#[test]
fn command_pause_cancellation_and_quantization_preserve_the_execution_boundary() {
    let mut h = Harness::new(8);
    h.clip("tone", 48);
    asset(&mut h, "tone", definition(Instrument::Single { clip: "tone".into() }));
    h.engine.advance_clock(100);
    let id = h.events.create(Arc::new(launch("tone"))).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.events.pause(id).unwrap();
    h.tick();
    assert!(h.receiver.is_empty());
    h.events.resume(id).unwrap();
    h.tick();
    let output = h.render(24_000);
    assert!(output[..23_900 * 2].iter().all(|value| *value == 0.0));
    assert!(output[23_900 * 2..].iter().any(|value| *value > 0.0));
    h.tick();
    let mut globals = definition(Instrument::Programmer { name: "globals".into() });
    globals.parameters.push(parameter(AudioEventParameterFlags::GLOBAL));
    h.events.create(Arc::new(globals)).unwrap();
    let action = command(EventCommand::SetGlobalParameter {
        parameter: "gain".into(),
        value: 0.2,
    });
    let control = h.events.create(Arc::new(action.clone())).unwrap();
    h.events.start(control, Quantization::NextBeat).unwrap();
    h.tick();
    assert_eq!(h.events.global_parameter("gain"), Some(1.0));
    h.engine.advance_clock(24_000);
    h.tick();
    assert_eq!(h.events.global_parameter("gain"), Some(0.2));
    let cancelled = begin(&mut h, action);
    h.events.key_off(cancelled).unwrap();
    h.events.set_global_parameter("gain", 1.0).unwrap();
    h.tick();
    assert_eq!(h.events.state(cancelled), EventState::Stopped);
    assert_eq!(h.events.global_parameter("gain"), Some(1.0));
}

#[test]
fn command_loading_failure_and_stop_before_load_leave_no_launched_event() {
    let mut h = Harness::new(8);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    h.definitions.insert("pending".into(), handle);
    let id = begin(&mut h, launch("pending"));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Playing);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    let missing = begin(&mut h, launch("missing"));
    h.tick();
    h.tick();
    assert_eq!(h.events.state(missing), EventState::Stopped);
    assert!(h.events.instance(missing).unwrap().error().unwrap().contains("missing"));
}

#[test]
fn command_cycles_and_shared_nested_depth_limit_bound_each_update() {
    for depth in [1, 16, 17] {
        let mut h = Harness::new(8);
        for i in 0..depth {
            let mut data = if depth == 1 {
                launch("event-0")
            } else if i + 1 == depth {
                definition(Instrument::Programmer { name: "leaf".into() })
            } else if i % 2 == 0 {
                launch(&format!("event-{}", i + 1))
            } else {
                definition(Instrument::Nested {
                    inherit_bus: false,
                    inherit_parameters: false,
                    event: format!("event-{}", i + 1),
                    parameters: Default::default(),
                })
            };
            data.name = format!("event-{i}");
            asset(&mut h, &format!("event-{i}"), data);
        }
        let root = h
            .events
            .create(Arc::clone(acacia_audio_event_model::engine::event_definition(
                &h.definitions["event-0"].get().unwrap(),
            )))
            .unwrap();
        h.events.start(root, Quantization::Immediate).unwrap();
        h.tick();
        h.tick();
        if depth == 16 {
            let leaf = launched(&h, "event-15");
            assert_eq!(h.events.state(leaf), EventState::Playing);
        } else {
            assert!(
                !h.events
                    .instances
                    .values()
                    .any(|instance| matches!(instance.definition().instrument, Instrument::Programmer { .. }))
            );
            assert_eq!(h.audio.voice_pool.virtual_count(), 0);
        }
        h.events.stop_all(AudioFade::IMMEDIATE).unwrap();
        h.tick();
        h.tick();
        assert_eq!(h.events.instances.len(), 1);
    }
}

#[test]
fn command_start_failure_keeps_existing_voices_and_rolls_back_new_globals() {
    let mut h = Harness::new(8);
    let mut data = definition(Instrument::Programmer { name: "pending".into() });
    data.max_instances = 1;
    data.stealing = StealingMode::None;
    let existing = h.events.create(Arc::new(data.clone())).unwrap();
    h.events.start(existing, Quantization::Immediate).unwrap();
    data.parameters.push(parameter(AudioEventParameterFlags::GLOBAL));
    asset(&mut h, "target", data);
    let id = begin(&mut h, launch("target"));
    h.tick();
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(h.events.instance(id).unwrap().error().unwrap().contains("limit"));
    assert_eq!(h.events.state(existing), EventState::Playing);
    assert_eq!(h.events.global_parameter("gain"), None);
    assert_eq!(h.events.instances.len(), 2);
}

#[test]
fn command_assets_roundtrip_and_expose_references_for_import() {
    let text = r#"
name = "start"
bus = "Master"
priority = 128
max_instances = 2
stealing = "oldest"
[instrument]
type = "command"
[instrument.command]
type = "start_event"
event = "music.acaciadata"
[instrument.command.parameters]
gain = 0.5
"#;
    let mut data: AudioEventDefinition = toml::from_str(text).unwrap();
    data.validate().unwrap();
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&data).unwrap()).unwrap(),
        data
    );
    assert_eq!(
        data.asset_references_mut()
            .into_iter()
            .map(|path| path.clone())
            .collect::<Vec<_>>(),
        vec!["music.acaciadata"]
    );
    assert!(
        EventCommand::StopEvent {
            event: "".into(),
            fade: AudioFade::IMMEDIATE
        }
        .validate()
        .is_err()
    );
    assert!(
        EventCommand::SetGlobalParameter {
            parameter: "gain".into(),
            value: f32::NAN
        }
        .validate()
        .is_err()
    );
    assert!(
        EventCommand::StopEvent {
            event: "event".into(),
            fade: AudioFade::linear(-1.0)
        }
        .validate()
        .is_err()
    );
}

#[test]
fn command_capacity_failure_and_snapshot_stop_release_runtime_resources() {
    let mut h = Harness::new(8);
    h.events = AudioEvents::new(&h.audio, 1, 123).unwrap();
    asset(
        &mut h,
        "target",
        definition(Instrument::Programmer { name: "pending".into() }),
    );
    let source = begin(&mut h, launch("target"));
    h.tick();
    h.tick();
    assert!(h.events.instance(source).unwrap().error().unwrap().contains("capacity"));
    assert_eq!(h.events.instances.len(), 1);
    h.events.release(source).unwrap();
    h.events = AudioEvents::new(&h.audio, 512, 0x6163_6163_6961).unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioSnapshot {
            name: "duck".into(),
            priority: 1,
            bus_volumes: vec![("Master".into(), -12.0)],
            effect_params: vec![],
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        },
    );
    h.snapshots.insert("duck".into(), handle);
    asset(
        &mut h,
        "snapshot",
        definition(Instrument::Snapshot {
            snapshot: "duck".into(),
            duration_seconds: None,
        }),
    );
    begin(&mut h, launch("snapshot"));
    h.tick();
    let snapshot = launched(&h, "snapshot");
    assert!(h.mixer.snapshot_active("duck"));
    h.render(1);
    begin(
        &mut h,
        command(EventCommand::StopEvent {
            event: "snapshot".into(),
            fade: AudioFade::IMMEDIATE,
        }),
    );
    h.tick();
    h.tick();
    assert!(h.events.instance(snapshot).is_none());
    assert!(!h.mixer.snapshot_active("duck"));
}
