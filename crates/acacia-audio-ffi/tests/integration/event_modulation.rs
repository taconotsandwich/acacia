use super::*;
use acacia_audio_ffi::ffi_types::{FfiAudioModulator, FfiAudioModulatorHandle};

#[test]
fn event_modulator_ffi_copies_validates_and_initializes_voice_slots() {
    let (mut world, rx) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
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
    let no_handle = FfiAudioModulatorHandle {
        id: 0,
        owner: 0,
        kind: 0,
        slot: 0,
    };
    let read = |id, slot| {
        kept(no_handle, |out| {
            acacia_audio_event_get_modulator(id, slot, out)
        })
    };
    let definition_of = |handle: FfiAudioModulatorHandle| {
        kept(empty, |out| acacia_audio_modulator_get(Some(&handle), out))
    };
    enter_world(&mut world, |scope| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        let (status, installed) = kept(no_handle, |out| {
            acacia_audio_event_set_modulator(id, 1, Some(&input), out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_audio_event_set_modulator(id, 1, None, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        let seed = input.seed;
        input.max = -1.0;
        assert_eq!(
            kept(installed, |out| acacia_audio_event_set_modulator(
                id,
                1,
                Some(&input),
                out
            )),
            (StatusCode::InvalidArgument, installed)
        );
        let (status, handle) = read(id, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            (handle.id, handle.kind, handle.owner, handle.slot),
            (installed.id, 1, id, 1)
        );
        let (status, value) = definition_of(handle);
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
            kept(no_handle, |out| acacia_audio_event_set_modulator(
                id, 8, None, out
            ))
            .0,
            StatusCode::InvalidArgument
        );
        assert_eq!(read(id, 8).0, StatusCode::InvalidArgument);
        input.kind = 255;
        assert_eq!(
            kept(no_handle, |out| acacia_audio_event_set_modulator(
                id,
                1,
                Some(&input),
                out
            ))
            .0,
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
            acacia_audio_modulator_remove(Some(&installed)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_modulator_remove(Some(&installed)),
            StatusCode::InvalidArgument
        );
        let (status, value) = read(id, 1);
        assert_eq!((status, value.id), (StatusCode::Ok, 0));
        scope.with_mut(tick);
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::SetVoiceModulator {
                slot: 1,
                modulator: None,
                ..
            }
        ));
        input.kind = 3;
        input.max = 0.5;
        let (status, retired) = kept(no_handle, |out| {
            acacia_audio_event_set_modulator(id, 1, Some(&input), out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(definition_of(retired).0, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_modulator_remove(Some(&retired)),
            StatusCode::InvalidArgument
        );
        assert_eq!(read(id, 0).0, StatusCode::InvalidArgument);
        assert_eq!(
            kept(no_handle, |out| acacia_audio_event_set_modulator(
                id, 0, None, out
            ))
            .0,
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}
