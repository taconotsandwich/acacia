use super::*;

#[test]
fn snapshot_instrument_uses_event_lifecycle_and_named_mix_queries_through_ffi() {
    let (mut world, receiver) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let definition: AudioEventDefinition = toml::from_str(
        r#"
name = "duck-event"
bus = "Master"
priority = 128
max_instances = 2
stealing = "none"
[instrument]
type = "snapshot"
snapshot = "duck.acaciadata"
"#,
    )
    .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
    let asset = alloc_asset_handle(UntypedHandle::from_typed(&handle));
    let snapshot = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&snapshot);
    acacia_loader::engine::handle_set_loaded(
        &snapshot,
        AudioSnapshot {
            name: "duck".into(),
            priority: 1,
            bus_volumes: vec![("Master".into(), -12.0)],
            effect_params: vec![],
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        },
    );
    let update = |world: &mut World| {
        let mut events = world.remove_resource::<AudioEvents>().unwrap();
        let mut audio = AudioState::from_audio(world.remove_resource::<Audio>().unwrap());
        let mut mixer = world.remove_resource::<AudioMixer>().unwrap();
        let mut beat = BeatClock::new(world.resource::<AudioClock>().dsp().clone());
        events.update(
            &mut audio,
            &mut mixer,
            &mut beat,
            |_| panic!("snapshot has no clip"),
            |_| panic!("snapshot has no child event"),
            |path| {
                assert_eq!(path, "duck.acaciadata");
                Ok(snapshot.clone())
            },
        );
        world.insert_resource(events);
        world.insert_resource(audio.into_audio());
        world.insert_resource(mixer);
    };
    // SAFETY: the name is 4 readable bytes.
    let active = || unsafe { acacia_audio_snapshot_is_active(b"duck".as_ptr(), 4) };
    enter_world(&mut world, |scope| {
        let first = create(asset);
        let second = create(asset);
        assert_eq!(acacia_audio_event_get_snapshot_intensity(first), 1.0);
        assert_eq!(
            acacia_audio_event_set_snapshot_intensity(first, 0.25, 0.0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_event_set_snapshot_intensity(second, 0.75, 0.0, 0),
            StatusCode::Ok
        );
        for value in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
            assert_eq!(
                acacia_audio_event_set_snapshot_intensity(first, value, 0.0, 0),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_event_set_snapshot_intensity(first, 0.5, -1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_snapshot_intensity(first, 0.5, 0.0, 255),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_event_get_snapshot_intensity(first), 0.25);
        release_asset_handle(asset).unwrap();
        assert_eq!(acacia_audio_event_start(first, 0, 1), StatusCode::Ok);
        assert_eq!(acacia_audio_event_start(second, 0, 1), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(acacia_audio_event_get_state(first), EventState::Sustaining as u8);
        assert_eq!(active(), 1);
        let commands: Vec<_> = receiver.try_iter().collect();
        let Some(AudioCommand::SetBusSnapshot { mix, .. }) = commands.last() else {
            panic!("missing snapshot mix");
        };
        let ramps = &mix.layers()[0].ramps;
        assert_eq!(ramps.len(), 2);
        assert_eq!(ramps[0].to_weight, 0.25);
        assert_eq!(ramps[1].to_weight, 0.75);
        assert_eq!(acacia_audio_event_stop(first, 0, 0), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(acacia_audio_event_get_state(first), EventState::Stopped as u8);
        assert_eq!(active(), 1);
        let commands: Vec<_> = receiver.try_iter().collect();
        let Some(AudioCommand::SetBusSnapshot { mix, .. }) = commands.last() else {
            panic!("missing remaining owner");
        };
        assert_eq!(mix.layers()[0].ramps.len(), 1);
        assert_eq!(mix.layers()[0].ramps[0].to_weight, 0.75);
        assert_eq!(acacia_audio_event_key_off(second), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(acacia_audio_event_get_state(second), EventState::Stopped as u8);
        assert_eq!(active(), 0);
        assert!(matches!(receiver.recv().unwrap(), AudioCommand::SetBusSnapshot { .. }));
        assert_eq!(acacia_audio_event_release(first), StatusCode::Ok);
        assert_eq!(acacia_audio_event_release(second), StatusCode::Ok);
        assert!(acacia_audio_event_get_snapshot_intensity(first).is_nan());
        assert_ne!(
            acacia_audio_event_set_snapshot_intensity(first, 0.5, 0.0, 0),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
}
