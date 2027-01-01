use super::support::{audio_world, kept, make_audio_handle, written};
use acacia_audio::engine::AudioState;
use acacia_audio::*;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event_model::Timeline;
use acacia_audio_ffi::ffi_types::FfiAudioPlacement;
use acacia_audio_ffi::*;
use acacia_audio_mixer::{
    event::parameter::AudioEventParameterFlags, event::parameter::AudioEventParameterInfo,
    event::parameter::ParameterKind,
};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::{Handle, UntypedHandle};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::{alloc_asset_handle, release_asset_handle};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[path = "event_banks.rs"]
mod banks;
#[path = "event_concurrency.rs"]
mod concurrency;
#[path = "event_effects.rs"]
mod effects;
#[path = "event_layers.rs"]
mod layers;
#[path = "event_listeners.rs"]
mod listeners;
#[path = "event_modulation.rs"]
mod modulation;
#[path = "event_modulation_control.rs"]
mod modulation_control;
#[path = "event_snapshots.rs"]
mod snapshots;
#[path = "event_time_stretch.rs"]
mod time_stretch;
#[path = "event_transition.rs"]
mod transition;

fn asset() -> u64 {
    asset_with_effects(Vec::new())
}

fn asset_with_effects(effects: Vec<AudioEffectPreset>) -> u64 {
    configured_asset(|definition| definition.effects = effects)
}

fn configured_asset(configure: impl FnOnce(&mut AudioEventDefinition)) -> u64 {
    let mut definition = AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "dialogue".into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(100),
        max_instances: 4,
        stealing: StealingMode::None,
        instrument: Instrument::Programmer { name: "speech".into() },
        parameters: vec![
            AudioEventParameterInfo {
                name: "mood".into(),
                kind: ParameterKind::Labeled {
                    labels: vec!["calm".into(), "激動".into()],
                    default: 0,
                },
                flags: AudioEventParameterFlags::empty(),
            },
            AudioEventParameterInfo {
                name: "intensity".into(),
                kind: ParameterKind::Continuous {
                    min: 0.0,
                    max: 1.0,
                    default: 0.5,
                },
                flags: AudioEventParameterFlags::GLOBAL,
            },
        ],
        automation: vec![],
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    };
    configure(&mut definition);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        acacia_audio_event_model::AudioEvent::from(definition)
    ));
    alloc_asset_handle(UntypedHandle::from_typed(&handle))
}

fn create(asset: u64) -> u32 {
    let id = written(|out| acacia_audio_event_create(asset, out)).unwrap();
    assert_ne!(id, 0);
    id
}

fn tick(world: &mut World) {
    let mut events = world.remove_resource::<AudioEvents>().unwrap();
    let mut audio = AudioState::from_audio(world.remove_resource::<Audio>().unwrap());
    let mut mixer = world.remove_resource::<AudioMixer>().unwrap();
    let mut beat = world
        .remove_resource::<BeatClock>()
        .unwrap_or_else(|| BeatClock::new(world.resource::<AudioClock>().dsp().clone()));
    events.update(
        &mut audio,
        &mut mixer,
        &mut beat,
        |_| panic!("programmer clip must not require a catalog lookup"),
        |_| panic!("programmer event has no child"),
        |_| panic!("no snapshot instrument"),
    );
    if let Some(mut queue) = world.get_resource_mut::<acacia_events::EngineEventQueue>() {
        let rate = beat.sample_rate();
        let notices: Vec<_> = events.drain_notices().collect();
        for notice in notices {
            events.publish_notice_to_engine_queue(&mut queue, &notice, rate);
        }
    }
    world.insert_resource(events);
    world.insert_resource(audio.into_audio());
    world.insert_resource(mixer);
    world.insert_resource(beat);
}

#[test]
fn event_creation_owns_definition_and_programmer_clip_until_released_playback_finishes() {
    let (mut world, rx) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 2, 17).unwrap();
    world.insert_resource(events);
    world.insert_resource(acacia_events::EngineEventQueue::new());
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
        assert_eq!(acacia_audio_event_start(id, 255, 1), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_event_get_state(id), EventState::Created as u8);
        assert_eq!(acacia_audio_event_start(id, 1, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::InvalidArgument);
        scope.with_mut(tick);
        id
    })
    .expect("no world is bound");
    let requested = enter_world(&mut world, |_| {
        let mut batch = [acacia_events::FfiEngineEvent::default(); 8];
        let mut info = acacia_events::FfiEngineEventBatchInfo::default();
        // SAFETY: `batch` holds 8 writable FfiEngineEvent slots.
        unsafe {
            acacia_scripting_core::ffi::events::acacia_events_drain(
                acacia_events::EventBlock::AUDIO_MASK,
                0,
                0,
                acacia_events::DRAIN_FLAG_ADVANCE_CURSOR,
                batch.as_mut_ptr(),
                8,
                std::ptr::null_mut(),
                0,
                Out::from(&mut info),
            );
        }
        batch[..info.read_count as usize].to_vec()
    })
    .unwrap();
    assert!(
        requested
            .iter()
            .any(|e| { e.event_id == acacia_events::EventId::AUDIO_PROGRAMMER_REQUEST.0 && e.u32_0 == id })
    );
    enter_world(&mut world, |scope| {
        assert!(rx.is_empty());
        let clip = make_audio_handle();
        assert_eq!(acacia_audio_event_set_programmer_clip(id, clip), StatusCode::Ok);
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_set_volume(id, 0.4), StatusCode::Ok);
        assert_eq!(acacia_audio_event_set_playback_rate(id, 1.5), StatusCode::Ok);
        assert_eq!(acacia_audio_event_pause(id), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_paused(id), 1);
        scope.with_mut(tick);
        assert!(rx.is_empty());
        assert_eq!(acacia_audio_event_resume(id), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice { start, clip_data, .. } = rx.recv().unwrap() else {
            panic!("play voice");
        };
        assert_eq!(start.volume, 0.4);
        assert_eq!(start.playback_rate, 1.5);
        assert_eq!(
            start.start_at.as_ref().map(AudioScheduledTime::deadline_sample),
            Some(0)
        );
        assert_eq!(clip_data.len(), 4);
        assert_eq!(acacia_audio_event_key_off(id), StatusCode::Ok);
        scope.with_mut(tick);
        assert!(matches!(rx.recv().unwrap(), AudioCommand::KeyOffVoice { .. }));
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(acacia_audio_event_is_released(id), 1);
        assert_eq!(acacia_audio_event_release(id), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_event_set_volume(id, 1.0), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_event_get_state(id), u8::MAX);
    })
    .expect("no world is bound");
    let events = world.resource::<AudioEvents>();
    let instance = events.instance(AudioEventId::from_raw(id)).unwrap();
    assert!(instance.is_released());
    assert_eq!(instance.state(), EventState::Playing);
    assert!(rx.is_empty(), "release must not send a stop command");
}

#[test]
fn ffi_event_parameters_share_globals_validate_labels_and_keep_values_on_failed_writes() {
    let (mut world, _rx) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let (first, second) = enter_world(&mut world, |scope| {
        let definition = asset();
        let first = create(definition);
        let second = create(definition);
        release_asset_handle(definition).unwrap();
        // SAFETY: each name and label points at its own bytes for the length
        // passed with it, and the null name comes with length 0.
        unsafe {
            assert_eq!(
                acacia_audio_event_set_parameter_label(first, b"mood".as_ptr(), 4, "激動".as_ptr(), 6),
                StatusCode::Ok
            );
            assert_eq!(acacia_audio_event_get_parameter(first, b"mood".as_ptr(), 4), 1.0);
            assert_eq!(acacia_audio_event_get_parameter(second, b"mood".as_ptr(), 4), 0.0);
            assert_eq!(
                acacia_audio_event_set_parameter(first, b"intensity".as_ptr(), 9, 0.75),
                StatusCode::Ok
            );
            assert_eq!(acacia_audio_get_global_parameter(b"intensity".as_ptr(), 9), 0.75);
            assert_eq!(acacia_audio_event_get_parameter(second, b"intensity".as_ptr(), 9), 0.75);
            assert_eq!(
                acacia_audio_set_global_parameter(b"intensity".as_ptr(), 9, f32::NAN),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_audio_get_global_parameter(b"intensity".as_ptr(), 9), 0.75);
            assert_eq!(
                acacia_audio_event_set_parameter_label(first, b"mood".as_ptr(), 4, b"missing".as_ptr(), 7),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_audio_event_get_parameter(first, b"mood".as_ptr(), 4), 1.0);
            assert!(acacia_audio_event_get_parameter(first, std::ptr::null(), 0).is_nan());
            assert!(acacia_audio_get_global_parameter(b"missing".as_ptr(), 7).is_nan());
        }
        assert_eq!(
            acacia_audio_event_set_playback_rate(first, f32::INFINITY),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_playback_rate(first), 1.0);
        assert_eq!(acacia_audio_event_stop(first, 0, 255), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_event_stop(first, 100, 3), StatusCode::Ok);
        assert_eq!(acacia_audio_event_get_state(first), EventState::Stopping as u8);
        scope.with_mut(tick);
        assert_eq!(acacia_audio_event_get_state(first), EventState::Stopped as u8);
        assert_eq!(acacia_audio_event_release(first), StatusCode::Ok);
        assert_eq!(acacia_audio_event_release(second), StatusCode::Ok);
        (first, second)
    })
    .expect("no world is bound");
    assert!(
        world
            .resource::<AudioEvents>()
            .instance(AudioEventId::from_raw(first))
            .is_none()
    );
    assert!(
        world
            .resource::<AudioEvents>()
            .instance(AudioEventId::from_raw(second))
            .is_none()
    );
    assert_eq!(acacia_audio_event_get_state(first), u8::MAX);
    assert_eq!(acacia_audio_event_start(first, 0, 1), StatusCode::InternalError);
}

#[test]
fn event_position_and_attachment_validate_before_changing_playback() {
    let (mut world, rx) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    world.register_component::<acacia_ecs::WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_ecs::WorldTransform2D::default());
    let raw = acacia_scripting_core::ffi::access::ffi_entity(entity);
    let id = enter_world(&mut world, |scope| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        let attached_2d = FfiAudioPlacement {
            entity: raw,
            kind: acacia_audio_ffi::device::placement::PLACEMENT_ATTACHED_2D,
            ..Default::default()
        };
        let attached_3d = FfiAudioPlacement {
            entity: raw,
            kind: acacia_audio_ffi::device::placement::PLACEMENT_ATTACHED_3D,
            ..Default::default()
        };
        let invalid_kind = FfiAudioPlacement {
            entity: raw,
            kind: 255,
            ..Default::default()
        };
        assert_eq!(acacia_audio_event_set_placement(id, Some(&attached_2d)), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_set_placement(id, Some(&attached_3d)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_placement(id, Some(&invalid_kind)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_placement(
                id,
                Some(&FfiAudioPlacement {
                    x: 2.0,
                    y: 3.0,
                    kind: acacia_audio_ffi::device::placement::PLACEMENT_AT_2D,
                    ..Default::default()
                })
            ),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_event_set_placement(
                id,
                Some(&FfiAudioPlacement {
                    x: f32::NAN,
                    kind: acacia_audio_ffi::device::placement::PLACEMENT_AT_3D,
                    ..Default::default()
                })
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
            acacia_audio_event_set_placement(
                id,
                Some(&FfiAudioPlacement {
                    x: 4.0,
                    y: 5.0,
                    z: 6.0,
                    kind: acacia_audio_ffi::device::placement::PLACEMENT_AT_3D,
                    ..Default::default()
                })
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
            acacia_audio_event_set_placement(
                id,
                Some(&FfiAudioPlacement {
                    entity: raw,
                    kind: acacia_audio_ffi::device::placement::PLACEMENT_ATTACHED_2D,
                    ..Default::default()
                })
            ),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[test]
fn event_creation_rejects_wrong_unloaded_and_released_asset_handles() {
    let (mut world, _rx) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    enter_world(&mut world, |_| {
        let wrong = make_audio_handle();
        let unloaded = Handle::<AudioEvent>::new(AssetId::new());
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
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let id = enter_world(&mut world, |_| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();

        assert_eq!(acacia_audio_event_get_timeline_position(id), 0.0);
        assert_eq!(acacia_audio_event_set_timeline_position(id, 1.5), StatusCode::Ok);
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
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    enter_world(&mut world, |scope| {
        let definition = configured_asset(|event| {
            event.sends = vec![
                VoiceSend {
                    bus: AudioBusId::MASTER,
                    level: 0.25,
                    tap: AudioSendTap::PostFader,
                },
                VoiceSend {
                    bus: AudioBusId::MASTER,
                    level: 0.5,
                    tap: AudioSendTap::PreFader,
                },
            ];
        });
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(acacia_audio_event_get_send(id, 0, 0), 0.25);
        assert_eq!(acacia_audio_event_get_send(id, 0, 1), 0.5);
        assert!(acacia_audio_event_get_send(id, 0, 2).is_nan());
        let clip = make_audio_handle();
        assert_eq!(acacia_audio_event_set_programmer_clip(id, clip), StatusCode::Ok);
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice { start, .. } = rx.recv().unwrap() else {
            panic!("play voice");
        };
        assert_eq!(
            start.sends[0],
            Some(VoiceSend {
                bus: AudioBusId::MASTER,
                level: 0.25,
                tap: AudioSendTap::PostFader
            })
        );
        assert_eq!(
            start.sends[1],
            Some(VoiceSend {
                bus: AudioBusId::MASTER,
                level: 0.5,
                tap: AudioSendTap::PreFader
            })
        );
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert!(acacia_audio_event_get_send(id, 0, 0).is_nan());
    })
    .expect("no world is bound");
}
