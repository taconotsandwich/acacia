use super::*;

/// The local selection `acacia_audio_event_get_listeners` reports for `id`.
fn local(id: u32) -> (StatusCode, (u8, u8, u8)) {
    let (mut present, mut mask, mut blend) = (99, 99, 99);
    let status = acacia_audio_event_get_listeners(
        id,
        Out::from(&mut present),
        Out::from(&mut mask),
        Out::from(&mut blend),
    );
    (status, (present, mask, blend))
}

/// The effective selection `acacia_audio_event_get_effective_listeners`
/// reports for `id`.
fn effective(id: u32) -> (StatusCode, (u8, u8)) {
    let (mut mask, mut blend) = (99, 99);
    let status =
        acacia_audio_event_get_effective_listeners(id, Out::from(&mut mask), Out::from(&mut blend));
    (status, (mask, blend))
}

#[test]
fn event_listener_ffi_validates_and_updates_prepared_voices() {
    let (mut world, rx) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let (id, voice_id) = enter_world(&mut world, |scope| {
        let definition = configured_asset(|definition| {
            definition.listeners = Some(ListenerSelection {
                mask: 0x80,
                blend: ListenerBlend::Weighted,
            });
        });
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        assert_eq!(local(id), (StatusCode::Ok, (1, 0x80, 1)));
        let (mut present, mut mask) = (7, 7);
        assert_eq!(
            acacia_audio_event_get_listeners(
                id,
                Out::from(&mut present),
                Out::from(&mut mask),
                Out::null(),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "blend: null pointer");
        assert_eq!((present, mask), (7, 7));
        let mut blend = 7;
        assert_eq!(
            acacia_audio_event_get_effective_listeners(id, Out::null(), Out::from(&mut blend)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "mask: null pointer");
        assert_eq!(blend, 7);
        for (present, blend) in [(2, 0), (1, 2)] {
            assert_eq!(
                acacia_audio_event_set_listeners(id, present, 0, blend),
                StatusCode::InvalidArgument
            );
        }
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
        assert_eq!(
            start.listeners,
            ListenerSelection {
                mask: 0x80,
                blend: ListenerBlend::Weighted
            }
        );
        assert_eq!(
            acacia_audio_event_set_listeners(id, 1, 0, 0),
            StatusCode::Ok
        );
        scope.with_mut(tick);
        assert!(rx.try_iter().any(|command| matches!(
            command,
            AudioCommand::SetVoiceListeners { voice_id: target, selection }
                if target == voice_id && selection.mask == 0
        )));
        assert_eq!(
            acacia_audio_event_set_listeners(id, 0, 0, 0),
            StatusCode::Ok
        );
        scope.with_mut(tick);
        assert_eq!(local(id), (StatusCode::Ok, (0, 0, 0)));
        assert_eq!(effective(id), (StatusCode::Ok, (255, 0)));
        (id, voice_id)
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .resource::<AudioState>()
            .voice_listeners(voice_id)
            .unwrap(),
        ListenerSelection::default()
    );
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(local(id).0, StatusCode::InvalidArgument);
        assert_eq!(effective(id).0, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_event_set_listeners(id, 0, 0, 0),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_event_set_listeners(id, 0, 0, 0),
        StatusCode::InternalError
    );
}
