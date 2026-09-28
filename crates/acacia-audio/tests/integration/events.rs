use super::support::{audio_world, kept, make_audio_handle, written};
use acacia_audio::event::{ParameterDefinition, ParameterFlags, ParameterKind, Timeline};
use acacia_audio::ffi::*;
use acacia_audio::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::{alloc_asset_handle, release_asset_handle};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioModulator, FfiVec2, FfiVec3, StatusCode};

#[path = "event_concurrency.rs"]
mod concurrency;
#[path = "event_effects.rs"]
mod effects;
#[path = "event_layers.rs"]
mod layers;
#[path = "event_snapshots.rs"]
mod snapshots;
#[path = "event_time_stretch.rs"]
mod time_stretch;

fn asset() -> u64 {
    asset_with_effects(Vec::new())
}

fn asset_with_effects(effects: Vec<EffectPreset>) -> u64 {
    configured_asset(|definition| definition.effects = effects)
}

fn configured_asset(configure: impl FnOnce(&mut AudioEventDefinition)) -> u64 {
    let mut definition = AudioEventDefinition {
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "dialogue".into(),
        bus: "Master".into(),
        priority: 100,
        max_instances: 4,
        stealing: StealingMode::None,
        instrument: Instrument::Programmer {
            name: "speech".into(),
        },
        parameters: vec![
            ParameterDefinition {
                name: "mood".into(),
                kind: ParameterKind::Labeled {
                    labels: vec!["calm".into(), "激動".into()],
                    default: 0,
                },
                flags: ParameterFlags::empty(),
            },
            ParameterDefinition {
                name: "intensity".into(),
                kind: ParameterKind::Continuous {
                    min: 0.0,
                    max: 1.0,
                    default: 0.5,
                },
                flags: ParameterFlags::GLOBAL,
            },
        ],
        automation: vec![],
        timeline: Timeline::default(),
        fade_in: Fade::NONE,
        fade_out: Fade::NONE,
    };
    configure(&mut definition);
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(definition));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

fn create(asset: u64) -> u32 {
    let id = written(|out| acacia_audio_event_create(asset, out)).unwrap();
    assert_ne!(id, 0);
    id
}

#[test]
fn event_modulator_ffi_copies_validates_and_initializes_voice_slots() {
    let (mut world, rx) = audio_world();
    world.insert_resource(AudioEvents::default());
    let mut input = FfiAudioModulator {
        seed: 0x1234_5678_abcd_ef01,
        kind: 3,
        waveform: 0,
        target: 0,
        target_pre_fader: 0,
        target_slot: 0,
        target_effect: 0,
        target_parameter: 0,
        amount: 0.0,
        source_bus: 0,
        source_inverted: 0,
        combination: 0,
        floor_db: 0.0,
        ceiling_db: 0.0,
        target_bus: 0,
        min: 0.25,
        max: 0.5,
        rate_hz: 0.0,
        phase: 0.0,
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        sustain: 0.0,
        release: 0.0,
    };
    let empty = FfiAudioModulator {
        seed: 0,
        kind: 0,
        min: 0.0,
        max: 0.0,
        ..input
    };
    let read = |id, slot| kept(empty, |out| acacia_audio_event_get_modulator(id, slot, out));
    enter_world(&mut world, |scope| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(
            acacia_audio_event_set_modulator(id, 1, Some(&input)),
            StatusCode::Ok
        );
        let seed = input.seed;
        input.max = -1.0;
        assert_eq!(
            acacia_audio_event_set_modulator(id, 1, Some(&input)),
            StatusCode::InvalidArgument
        );
        let (status, value) = read(id, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            (value.kind, value.min, value.max, value.seed),
            (3, 0.25, 0.5, seed)
        );
        assert_eq!(
            acacia_audio_event_get_modulator(id, 1, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_modulator(id, 8, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(read(id, 8).0, StatusCode::InvalidArgument);
        input.kind = 255;
        assert_eq!(
            acacia_audio_event_set_modulator(id, 1, Some(&input)),
            StatusCode::InvalidArgument
        );
        let clip = make_audio_handle();
        assert_eq!(
            acacia_audio_event_set_programmer_clip(id, clip),
            StatusCode::Ok
        );
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("play voice")
        };
        assert_eq!(start.modulators[0], None);
        assert_eq!(
            start.modulators[1],
            Some(Modulator::volume(ModulatorSource::Random {
                min: 0.25,
                max: 0.5,
                rate_hz: 0.0,
                seed,
            }))
        );
        assert_eq!(
            acacia_audio_event_set_modulator(id, 1, None),
            StatusCode::Ok
        );
        let (status, value) = read(id, 1);
        assert_eq!((status, value.kind), (StatusCode::Ok, 0));
        scope.with_mut(tick);
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::SetVoiceModulator {
                slot: 1,
                modulator: None,
                ..
            }
        ));
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(read(id, 0).0, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_event_set_modulator(id, 0, None),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

fn tick(world: &mut World) {
    let mut events = world.remove_resource::<AudioEvents>().unwrap();
    let mut audio = world.remove_resource::<AudioState>().unwrap();
    let mut mixer = world.remove_resource::<AudioMixer>().unwrap();
    let beat = BeatClock::new(world.resource::<AudioClock>().0.clone());
    events.update(
        &mut audio,
        &mut mixer,
        &beat,
        |_| panic!("programmer clip must not require a catalog lookup"),
        |_| panic!("programmer event has no child"),
        |_| panic!("no snapshot instrument"),
    );
    world.insert_resource(events);
    world.insert_resource(audio);
    world.insert_resource(mixer);
}

#[test]
fn event_creation_owns_definition_and_programmer_clip_until_released_playback_finishes() {
    let (mut world, rx) = audio_world();
    world.insert_resource(AudioEvents::new(2, 17));
    let id = enter_world(&mut world, |scope| {
        let definition = asset();
        assert_eq!(
            acacia_audio_event_create(definition, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(acacia_audio_event_get_state(id), EventState::Created as u8);
        assert_eq!(
            acacia_audio_event_start(id, 255, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_state(id), EventState::Created as u8);
        assert_eq!(acacia_audio_event_start(id, 1, 1), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_start(id, 0, 1),
            StatusCode::InvalidArgument
        );
        scope.with_mut(tick);
        id
    })
    .expect("no world is bound");
    assert!(
        matches!(world.resource_mut::<AudioEvents>().poll_managed_notice(), Some(AudioNotice::ProgrammerRequest { event, .. }) if event == AudioEventId(id))
    );
    enter_world(&mut world, |scope| {
        assert!(rx.is_empty());
        let clip = make_audio_handle();
        assert_eq!(
            acacia_audio_event_set_programmer_clip(id, clip),
            StatusCode::Ok
        );
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_set_volume(id, 0.4), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_set_playback_rate(id, 1.5),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_event_pause(id), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_paused(id), 1);
        scope.with_mut(tick);
        assert!(rx.is_empty());
        assert_eq!(acacia_audio_event_resume(id), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice {
            start, clip_data, ..
        } = rx.recv().unwrap()
        else {
            panic!("play voice");
        };
        assert_eq!(start.volume, 0.4);
        assert_eq!(start.playback_rate, 1.5);
        assert_eq!(start.start_at, Some(0));
        assert_eq!(clip_data.len(), 4);
        assert_eq!(acacia_audio_event_key_off(id), StatusCode::Ok);
        scope.with_mut(tick);
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::KeyOffVoice { .. }
        ));
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(acacia_audio_event_is_released(id), 1);
        assert_eq!(acacia_audio_event_release(id), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_event_set_volume(id, 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_state(id), u8::MAX);
    })
    .expect("no world is bound");
    let events = world.resource::<AudioEvents>();
    let instance = events.instance(AudioEventId(id)).unwrap();
    assert!(instance.is_released());
    assert_eq!(instance.state(), EventState::Playing);
    assert!(rx.is_empty(), "release must not send a stop command");
}

#[test]
fn ffi_event_parameters_share_globals_validate_labels_and_keep_values_on_failed_writes() {
    let (mut world, _rx) = audio_world();
    world.insert_resource(AudioEvents::default());
    let (first, second) = enter_world(&mut world, |scope| {
        let definition = asset();
        let first = create(definition);
        let second = create(definition);
        release_asset_handle(definition).unwrap();
        // SAFETY: each name and label points at its own bytes for the length
        // passed with it, and the null name comes with length 0.
        unsafe {
            assert_eq!(
                acacia_audio_event_set_parameter_label(
                    first,
                    b"mood".as_ptr(),
                    4,
                    "激動".as_ptr(),
                    6
                ),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_event_get_parameter(first, b"mood".as_ptr(), 4),
                1.0
            );
            assert_eq!(
                acacia_audio_event_get_parameter(second, b"mood".as_ptr(), 4),
                0.0
            );
            assert_eq!(
                acacia_audio_event_set_parameter(first, b"intensity".as_ptr(), 9, 0.75),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_audio_get_global_parameter(b"intensity".as_ptr(), 9),
                0.75
            );
            assert_eq!(
                acacia_audio_event_get_parameter(second, b"intensity".as_ptr(), 9),
                0.75
            );
            assert_eq!(
                acacia_audio_set_global_parameter(b"intensity".as_ptr(), 9, f32::NAN),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_get_global_parameter(b"intensity".as_ptr(), 9),
                0.75
            );
            assert_eq!(
                acacia_audio_event_set_parameter_label(
                    first,
                    b"mood".as_ptr(),
                    4,
                    b"missing".as_ptr(),
                    7
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_audio_event_get_parameter(first, b"mood".as_ptr(), 4),
                1.0
            );
            assert!(acacia_audio_event_get_parameter(first, std::ptr::null(), 0).is_nan());
            assert!(acacia_audio_get_global_parameter(b"missing".as_ptr(), 7).is_nan());
        }
        assert_eq!(
            acacia_audio_event_set_playback_rate(first, f32::INFINITY),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_playback_rate(first), 1.0);
        assert_eq!(
            acacia_audio_event_stop(first, 0, 255),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_stop(first, 100, 3), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_get_state(first),
            EventState::Stopping as u8
        );
        scope.with_mut(tick);
        assert_eq!(
            acacia_audio_event_get_state(first),
            EventState::Stopped as u8
        );
        assert_eq!(acacia_audio_event_release(first), StatusCode::Ok);
        assert_eq!(acacia_audio_event_release(second), StatusCode::Ok);
        (first, second)
    })
    .expect("no world is bound");
    assert!(
        world
            .resource::<AudioEvents>()
            .instance(AudioEventId(first))
            .is_none()
    );
    assert!(
        world
            .resource::<AudioEvents>()
            .instance(AudioEventId(second))
            .is_none()
    );
    assert_eq!(acacia_audio_event_get_state(first), u8::MAX);
    assert_eq!(
        acacia_audio_event_start(first, 0, 1),
        StatusCode::InternalError
    );
}

#[test]
fn event_position_and_attachment_validate_before_changing_playback() {
    let (mut world, rx) = audio_world();
    world.insert_resource(AudioEvents::default());
    world.register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_ecs::GlobalTransform2D::default());
    let raw = acacia_scripting_core::ffi::access::ffi_entity(entity);
    let id = enter_world(&mut world, |scope| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(acacia_audio_event_attach(id, raw, 0), StatusCode::Ok);
        assert_eq!(acacia_audio_event_attach(id, raw, 2), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_attach(id, raw, 3),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_attach(id, raw, 255),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_position2d(id, FfiVec2 { x: 2.0, y: 3.0 }),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_event_set_position3d(
                id,
                FfiVec3 {
                    x: f32::NAN,
                    y: 0.0,
                    z: 0.0
                }
            ),
            StatusCode::InvalidArgument
        );
        let clip = make_audio_handle();
        assert_eq!(
            acacia_audio_event_set_programmer_clip(id, clip),
            StatusCode::Ok
        );
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("play voice");
        };
        assert_eq!(
            start.spatial.unwrap().position,
            glam::Vec3::new(2.0, 3.0, 0.0)
        );
        assert_eq!(
            acacia_audio_event_set_position3d(
                id,
                FfiVec3 {
                    x: 4.0,
                    y: 5.0,
                    z: 6.0
                }
            ),
            StatusCode::Ok
        );
        scope.with_mut(tick);
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoicePosition { position, .. } if position == glam::Vec3::new(4.0, 5.0, 6.0))
        );
        id
    })
    .expect("no world is bound");
    world.despawn(entity);
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_event_attach(id, raw, 0),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn event_creation_rejects_wrong_unloaded_and_released_asset_handles() {
    let (mut world, _rx) = audio_world();
    world.insert_resource(AudioEvents::default());
    enter_world(&mut world, |_| {
        let wrong = make_audio_handle();
        let unloaded = Handle::<AudioEventDefinition>::new(AssetId::new());
        let unloaded = alloc_asset_handle(UntypedHandle::from_typed(&unloaded));
        let released = asset();
        release_asset_handle(released).unwrap();
        for handle in [0, wrong, unloaded, released, u64::MAX] {
            assert_eq!(
                kept(123, |out| acacia_audio_event_create(handle, out)),
                (StatusCode::InvalidArgument, 123)
            );
        }
        release_asset_handle(wrong).unwrap();
        release_asset_handle(unloaded).unwrap();
    })
    .expect("no world is bound");
}

#[test]
fn timeline_position_moves_through_ffi_and_keeps_its_value_on_bad_writes() {
    let (mut world, _rx) = audio_world();
    world.insert_resource(AudioEvents::default());
    let id = enter_world(&mut world, |_| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();

        assert_eq!(acacia_audio_event_get_timeline_position(id), 0.0);
        assert_eq!(
            acacia_audio_event_set_timeline_position(id, 1.5),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_event_get_timeline_position(id), 1.5);
        for seconds in [-1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                acacia_audio_event_set_timeline_position(id, seconds),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(acacia_audio_event_get_timeline_position(id), 1.5);
        assert_eq!(
            acacia_audio_event_set_timeline_position(id + 1, 0.0),
            StatusCode::InvalidArgument
        );
        id
    })
    .expect("no world is bound");

    assert_eq!(
        acacia_audio_event_set_timeline_position(id, 0.0),
        StatusCode::InternalError
    );
}

#[test]
fn event_send_ffi_preserves_taps_and_applies_routes_to_initial_voice() {
    let (mut world, rx) = audio_world();
    world.insert_resource(AudioEvents::default());
    enter_world(&mut world, |scope| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(acacia_audio_event_set_send(id, 0, 0.25, 0), StatusCode::Ok);
        assert_eq!(acacia_audio_event_set_send(id, 0, 0.5, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_send(id, 0, 0), 0.25);
        assert_eq!(acacia_audio_event_get_send(id, 0, 1), 0.5);
        assert_eq!(
            acacia_audio_event_set_send(id, 0, -1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_send(id, 0, 1.0, 2),
            StatusCode::InvalidArgument
        );
        assert!(acacia_audio_event_get_send(id, 0, 2).is_nan());
        let clip = make_audio_handle();
        assert_eq!(
            acacia_audio_event_set_programmer_clip(id, clip),
            StatusCode::Ok
        );
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("play voice");
        };
        assert_eq!(
            start.sends[0],
            Some(VoiceSend {
                bus: BusId(0),
                level: 0.25,
                tap: SendTap::PostFader
            })
        );
        assert_eq!(
            start.sends[1],
            Some(VoiceSend {
                bus: BusId(0),
                level: 0.5,
                tap: SendTap::PreFader
            })
        );
        assert_eq!(acacia_audio_event_remove_send(id, 0, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_send(id, 0, 1), 0.0);
        assert_eq!(acacia_audio_event_get_send(id, 0, 0), 0.25);
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_remove_send(id, 0, 0),
            StatusCode::InvalidArgument
        );
        assert!(acacia_audio_event_get_send(id, 0, 0).is_nan());
    })
    .expect("no world is bound");
}
