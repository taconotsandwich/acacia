use acacia_audio::{AudioCommand, AudioConfig, AudioMixer, AudioState, BusConfig};
use acacia_audio_ffi::ffi_types::FfiAudioSidechain;
use acacia_audio_ffi::*;
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioConfig {
        buses: vec![
            BusConfig {
                name: "Music".into(),
                id: Some(42),
                ..Default::default()
            },
            BusConfig {
                name: "Return".into(),
                id: Some(701),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(tx, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(audio);
    (world, rx)
}

#[test]
fn voice_send_ffi_preserves_taps_and_reports_rejected_changes() {
    let (mut world, rx) = world();
    let clip = acacia_audio::AudioClip::buffered(
        std::sync::Arc::from([1.0; 4]),
        48_000,
        1,
        4,
        4.0 / 48_000.0,
    );
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &Default::default())
        .unwrap();
    rx.recv().unwrap();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_voice_set_send(voice.0, 701, 0.25, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_get_send(voice.0, 701, 0), 0.25);
        assert_eq!(
            acacia_audio_voice_remove_send(voice.0, 701, 0),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_voice_get_send(voice.0, 701, 0), 0.25);
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoiceSend { voice_id, send } if voice_id == voice && send.bus.0 == 701 && send.level == 0.25)
        );
        assert_eq!(
            acacia_audio_voice_set_send(voice.0, 701, 0.5, 1),
            StatusCode::Ok
        );
        rx.recv().unwrap();
        assert_eq!(acacia_audio_voice_get_send(voice.0, 701, 1), 0.5);
        assert_eq!(acacia_audio_voice_get_send(voice.0, 701, 0), 0.25);
        assert_eq!(
            acacia_audio_voice_set_send(voice.0, 701, 1.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_send(voice.0, 12345, 1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_send(voice.0, 701, f32::NAN, 0),
            StatusCode::InvalidArgument
        );
        assert!(acacia_audio_voice_get_send(u32::MAX, 701, 0).is_nan());
        assert_eq!(
            acacia_audio_voice_remove_send(voice.0, 701, 0),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_get_send(voice.0, 701, 0), 0.0);
        assert_eq!(acacia_audio_voice_get_send(voice.0, 701, 1), 0.5);
    })
    .expect("no world is bound");
}

#[test]
fn sends_keep_taps_independent_and_reject_cycles_and_backpressure() {
    let (mut world, rx) = world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_bus_get_send(42, 701, 0), 0.0);
        assert_eq!(acacia_audio_bus_set_send(42, 701, 0.25, 0), StatusCode::Ok);
        assert_eq!(acacia_audio_bus_get_send(42, 701, 0), 0.25);
        assert_eq!(
            acacia_audio_bus_remove_send(42, 701, 0),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_bus_get_send(42, 701, 0), 0.25);
        rx.recv().unwrap();
        assert_eq!(acacia_audio_bus_set_send(42, 701, 0.5, 1), StatusCode::Ok);
        rx.recv().unwrap();
        assert_eq!(acacia_audio_bus_get_send(42, 701, 1), 0.5);
        assert_eq!(acacia_audio_bus_get_send(42, 701, 0), 0.25);
        assert_eq!(
            acacia_audio_bus_set_send(701, 42, 1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_bus_set_send(42, 701, f32::NAN, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_bus_set_send(42, 701, 1.0, 2),
            StatusCode::InvalidArgument
        );
        assert!(acacia_audio_bus_get_send(42, 700, 0).is_nan());
        assert_eq!(acacia_audio_bus_remove_send(42, 701, 0), StatusCode::Ok);
        rx.recv().unwrap();
        assert_eq!(acacia_audio_bus_get_send(42, 701, 0), 0.0);
        assert_eq!(acacia_audio_bus_get_send(42, 701, 1), 0.5);
        assert_eq!(
            acacia_audio_bus_set_send(701, 42, 1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_bus_remove_send(42, 701, 1), StatusCode::Ok);
        rx.recv().unwrap();
        assert_eq!(acacia_audio_bus_set_send(701, 42, 1.0, 0), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_audio_bus_clear_sidechain(42),
        StatusCode::InternalError
    );
}

#[test]
fn sidechain_converts_seconds_and_preserves_control_on_rejected_changes() {
    let (mut world, rx) = world();
    enter_world(&mut world, |_| {
        let mut settings = FfiAudioSidechain {
            threshold_db: -24.0,
            ratio: 4.0,
            attack_seconds: 0.01,
            release_seconds: 0.1,
        };
        assert_eq!(
            acacia_audio_bus_set_sidechain(701, 42, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "settings: null pointer");
        assert_eq!(
            acacia_audio_bus_set_sidechain(701, 42, Some(&settings)),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_bus_clear_sidechain(701), StatusCode::PoolFull);
        let AudioCommand::SetBusSidechain {
            bus,
            sidechain: Some(duck),
        } = rx.recv().unwrap()
        else {
            panic!("sidechain command")
        };
        assert_eq!((bus.0, duck.key_bus.0), (701, 42));
        assert_eq!((duck.attack_ms, duck.release_ms), (10.0, 100.0));
        assert_eq!(
            acacia_audio_bus_set_send(701, 42, 0.5, 0),
            StatusCode::InvalidArgument
        );
        settings.ratio = 0.5;
        assert_eq!(
            acacia_audio_bus_set_sidechain(701, 42, Some(&settings)),
            StatusCode::InvalidArgument
        );
        settings.ratio = 4.0;
        settings.attack_seconds = f32::MAX;
        assert_eq!(
            acacia_audio_bus_set_sidechain(701, 42, Some(&settings)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_bus_clear_sidechain(701), StatusCode::Ok);
        let AudioCommand::SetBusSidechain { sidechain, .. } = rx.recv().unwrap() else {
            panic!("clear command")
        };
        assert!(sidechain.is_none());
        assert_eq!(acacia_audio_bus_set_send(701, 42, 0.5, 0), StatusCode::Ok);
    })
    .expect("no world is bound");
}
