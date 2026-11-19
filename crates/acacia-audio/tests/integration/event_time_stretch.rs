use super::*;

#[test]
fn parameter_ffi_drives_authored_transposition_without_changing_base_controls() {
    let (mut world, rx) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let voice_id = enter_world(&mut world, |scope| {
        let asset = configured_asset(|definition| {
            definition.automation.push(
                Automation::new(
                    "intensity",
                    AutomationTarget::Transposition,
                    vec![(0.0, -12.0), (1.0, 12.0)],
                )
                .unwrap(),
            );
        });
        let id = create(asset);
        release_asset_handle(asset).unwrap();
        let clip = make_audio_handle();
        assert_eq!(
            acacia_audio_event_set_programmer_clip(id, clip),
            StatusCode::Ok
        );
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::PlayVoice {
            voice_id, start, ..
        } = rx.recv().unwrap()
        else {
            panic!("play voice")
        };
        assert!(start.time_stretch.is_none());
        // SAFETY: the name points at its 9 bytes.
        let status = unsafe { acacia_audio_set_global_parameter(b"intensity".as_ptr(), 9, 1.0) };
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(tick);
        let AudioCommand::SetVoiceTimeStretch {
            options, prepared, ..
        } = rx.recv().unwrap()
        else {
            panic!("mapped pitch")
        };
        assert_eq!(options.transpose_semitones, 12.0);
        assert_eq!(options.tempo, 1.0);
        assert!(prepared.is_some());
        let (mut tempo, mut transpose, mut quality) = (0.0_f32, 99.0_f32, 255_u8);
        assert_eq!(
            acacia_audio_event_get_time_stretch(
                id,
                Out::from(&mut tempo),
                Out::from(&mut transpose),
                Out::from(&mut quality),
            ),
            StatusCode::Ok
        );
        // SAFETY: the name points at its 9 bytes.
        let status = unsafe { acacia_audio_event_set_parameter(id, b"intensity".as_ptr(), 9, 0.0) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((tempo, transpose), (1.0, 0.0));
        scope.with_mut(tick);
        voice_id
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .resource::<AudioState>()
            .time_stretch(voice_id)
            .unwrap()
            .transpose_semitones,
        -12.0
    );
}

#[test]
fn event_processing_ffi_validates_preserves_and_reaches_prepared_voices() {
    let (mut world, rx) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let (id, voice_id) = enter_world(&mut world, |scope| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(
            acacia_audio_event_set_time_stretch(id, 0.75, 7.0, 0),
            StatusCode::Ok
        );
        for (tempo, transpose, quality) in [
            (f32::NAN, 0.0, 0),
            (0.0, 0.0, 0),
            (1.0, 25.0, 0),
            (1.0, 0.0, 255),
        ] {
            assert_eq!(
                acacia_audio_event_set_time_stretch(id, tempo, transpose, quality),
                StatusCode::InvalidArgument
            );
        }
        let (mut tempo, mut transpose, mut quality) = (99.0_f32, 99.0_f32, 99_u8);
        assert_eq!(
            acacia_audio_event_get_time_stretch(
                id,
                Out::from(&mut tempo),
                Out::from(&mut transpose),
                Out::null(),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "quality: null pointer");
        assert_eq!((tempo, transpose, quality), (99.0, 99.0, 99));
        assert_eq!(
            acacia_audio_event_get_time_stretch(
                id,
                Out::from(&mut tempo),
                Out::from(&mut transpose),
                Out::from(&mut quality),
            ),
            StatusCode::Ok
        );
        assert_eq!((tempo, transpose, quality), (0.75, 7.0, 0));
        let clip = make_audio_handle();
        assert_eq!(
            acacia_audio_event_set_programmer_clip(id, clip),
            StatusCode::Ok
        );
        release_asset_handle(clip).unwrap();
        assert_eq!(acacia_audio_event_start(id, 0, 1), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_set_time_stretch(id, 1.0, 0.0, 2),
            StatusCode::InvalidArgument
        );
        scope.with_mut(tick);
        let AudioCommand::PlayVoice {
            start, voice_id, ..
        } = rx.recv().unwrap()
        else {
            panic!("play voice")
        };
        assert!(start.time_stretch.is_some());
        assert_eq!(acacia_audio_event_set_tempo(id, 0.5), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_set_transpose_semitones(id, -3.0),
            StatusCode::Ok
        );
        scope.with_mut(tick);
        (id, voice_id)
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .resource::<AudioState>()
            .time_stretch(voice_id)
            .unwrap(),
        TimeStretchOptions {
            tempo: 0.5,
            transpose_semitones: -3.0,
            quality: TimeStretchQuality::LowLatency,
        }
    );
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        let (mut tempo, mut transpose, mut quality) = (0.0_f32, 0.0_f32, 0_u8);
        assert_eq!(
            acacia_audio_event_get_time_stretch(
                id,
                Out::from(&mut tempo),
                Out::from(&mut transpose),
                Out::from(&mut quality),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_set_tempo(id, 2.0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_event_set_tempo(id, 2.0),
        StatusCode::InternalError
    );
}
