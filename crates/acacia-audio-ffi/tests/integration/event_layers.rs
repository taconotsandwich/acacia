use super::*;
use acacia_audio_core::engine::AudioClipInternal;

#[test]
fn layered_assets_use_the_existing_event_abi_for_playback_and_controls() {
    let (mut world, receiver) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let definition: AudioEventDefinition = toml::from_str(
        r#"
name = "layers"
bus = "Master"
priority = 128
max_instances = 2
stealing = "oldest"
[instrument]
type = "layered"
[[instrument.layers]]
clip = "tone"
volume = 0.25
[[instrument.layers]]
clip = "tone"
volume = 0.5
playback_rate = 2.0
[[timeline.markers]]
name = "chorus"
position_seconds = 0.001
[[timeline.transitions]]
name = "to-chorus"
bridge_seconds = 0.002
[timeline.transitions.destination]
type = "marker"
name = "chorus"
[timeline.transitions.instrument]
clip = "tone"
volume = 0.25
"#,
    )
    .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(definition));
    let asset = alloc_asset_handle(UntypedHandle::from_typed(&handle));
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    acacia_loader::engine::handle_set_loaded(
        &clip,
        AudioClip::buffered(vec![0.5; 512].into(), 48_000, 1, 512, 512.0 / 48_000.0),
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
            |path| {
                assert_eq!(path, "tone");
                Ok(clip.clone())
            },
            |_| panic!("clip layers have no event references"),
            |_| panic!("no snapshot instrument"),
        );
        world.insert_resource(events);
        world.insert_resource(audio.into_audio());
        world.insert_resource(mixer);
    };
    enter_world(&mut world, |scope| {
        let id = create(asset);
        release_asset_handle(asset).unwrap();
        assert_eq!(acacia_audio_event_set_volume(id, 0.5), StatusCode::Ok);
        assert_eq!(acacia_audio_event_set_playback_rate(id, 0.5), StatusCode::Ok);
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(receiver.len(), 1);
        let command = receiver.recv().unwrap();
        assert!(matches!(&command, AudioCommand::PlayGroup(_)));
        {
            let mut engine =
                acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&AudioMixerSettings::default());
            engine.apply_command(command).unwrap();
            let mut output = [0.0; 16];
            engine.render(&mut output, 8, 2, 48_000);
            let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * 0.375;
            assert!(output.iter().all(|sample| (sample - expected).abs() < 1e-6));
        }
        assert_eq!(acacia_audio_event_pause(id), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(receiver.len(), 2);
        assert!(
            receiver
                .try_iter()
                .all(|command| matches!(command, AudioCommand::PauseVoice { .. }))
        );
        assert_eq!(acacia_audio_event_resume(id), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(receiver.len(), 2);
        assert!(
            receiver
                .try_iter()
                .all(|command| matches!(command, AudioCommand::ResumeVoice { .. }))
        );
        assert_eq!(acacia_audio_event_set_timeline_position(id, 0.002), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(acacia_audio_event_get_timeline_position(id), 0.002);
        let transition = receiver.recv().unwrap();
        assert!(matches!(transition, AudioCommand::TransitionGroup(_)));
        {
            let mut engine =
                acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&AudioMixerSettings::default());
            engine.apply_command(transition).unwrap();
            let mut output = [0.0; 256];
            engine.render(&mut output, 128, 2, 48_000);
            let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * 0.375;
            assert!((output[254] - expected).abs() < 1e-6);
        }
        // SAFETY: each name pointer is null with length 0 or a byte string
        // literal of exactly `len` bytes.
        let (empty, missing, unknown_policy) = unsafe {
            (
                acacia_audio_event_trigger_transition(id, std::ptr::null(), 0, u8::MAX),
                acacia_audio_event_trigger_transition(id, b"missing".as_ptr(), 7, u8::MAX),
                acacia_audio_event_trigger_transition(id, b"to-chorus".as_ptr(), 9, 2),
            )
        };
        assert_ne!(empty, StatusCode::Ok);
        assert_ne!(missing, StatusCode::Ok);
        assert_ne!(unknown_policy, StatusCode::Ok);
        for policy in [0, 1, u8::MAX] {
            // SAFETY: the name is a byte string literal of exactly `len` bytes.
            let status = unsafe { acacia_audio_event_trigger_transition(id, b"to-chorus".as_ptr(), 9, policy) };
            assert_eq!(status, StatusCode::Ok);
        }
        scope.with_mut(update);
        assert!(matches!(receiver.recv().unwrap(), AudioCommand::TransitionGroup(_)));
        assert_eq!(acacia_audio_event_stop(id, 0, 0), StatusCode::Ok);
        scope.with_mut(update);
        assert_eq!(receiver.len(), 2);
        assert!(
            receiver
                .try_iter()
                .all(|command| matches!(command, AudioCommand::StopVoice { .. }))
        );
    })
    .expect("no world is bound");
}
