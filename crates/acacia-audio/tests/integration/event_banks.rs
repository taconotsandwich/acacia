use super::*;
#[cfg(feature = "test-support")]
use acacia_scripting_core::FfiAudioBankInfo;

#[cfg(feature = "test-support")]
const BLANK_INFO: FfiAudioBankInfo = FfiAudioBankInfo {
    id: 0,
    clip_count: 0,
    residency_leases: 0,
    pinned: 0,
    unloading: 0,
};

#[cfg(feature = "test-support")]
fn info(bank: u64) -> (StatusCode, FfiAudioBankInfo) {
    kept(BLANK_INFO, |out| acacia_audio_bank_get_info(bank, out))
}

#[test]
#[cfg(feature = "test-support")]
fn event_abi_retains_bank_after_caller_release_until_rendered_completion() {
    let (mut world, receiver) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 8, 17);
    world.insert_resource(events);
    let first = enter_world(&mut world, |scope| {
        let source = make_audio_handle();
        let bank = written(|out| {
            // SAFETY: the name is readable for 10 bytes.
            unsafe { acacia_audio_bank_create(b"event-bank".as_ptr(), 10, out) }
        })
        .unwrap();
        // SAFETY: the name is readable for 4 bytes.
        let inserted = unsafe { acacia_audio_bank_insert_clip(bank, b"tone".as_ptr(), 4, source) };
        assert_eq!(inserted, StatusCode::Ok);
        release_asset_handle(source).unwrap();
        let asset = configured_asset(|definition| {
            definition.instrument = Instrument::Single {
                clip: format!("bank:{bank}/tone"),
            };
        });
        let first = create(asset);
        let second = create(asset);
        release_asset_handle(asset).unwrap();
        assert_eq!(acacia_audio_event_start(first, 0, 1), StatusCode::Ok);
        let (status, value) = info(bank);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.residency_leases, 1);
        assert_eq!(acacia_audio_bank_unload(bank), StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_start(second, 0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_event_get_state(second),
            EventState::Created as u8
        );
        assert_eq!(acacia_audio_event_release(second), StatusCode::Ok);
        assert_eq!(acacia_audio_event_release(first), StatusCode::Ok);
        let (status, value) = info(bank);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!((value.residency_leases, value.unloading), (1, 1));
        scope.with_mut(tick);
        let mut engine =
            acacia_audio::testing::MixerEngine::new_from_config(&AudioConfig::default());
        for command in receiver.try_iter() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut [0.0; 8], 4, 2, 48_000);
        engine.drain_reclaims();
        scope.with_mut(tick);
        assert_eq!(info(bank).0, StatusCode::InvalidArgument);
        first
    })
    .expect("no world is bound");
    assert!(
        world
            .resource::<AudioEvents>()
            .instance(AudioEventId(first))
            .is_none()
    );
    assert_eq!(
        world
            .resource::<AudioState>()
            .banks()
            .sample_memory()
            .pcm_bytes,
        0
    );
}
