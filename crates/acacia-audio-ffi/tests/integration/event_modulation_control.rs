use super::*;
use acacia_audio_ffi::ffi_types::FfiAudioModulatorHandle;

#[test]
fn event_modulator_ffi_restarts_and_releases_live_handles() {
    let (mut world, _rx) = audio_world();
    let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let no_handle = FfiAudioModulatorHandle {
        id: 0,
        owner: 0,
        kind: 0,
        slot: 0,
    };
    enter_world(&mut world, |_| {
        let definition = configured_asset(|event| {
            event.modulators = vec![AudioModulator::Ahdsr {
                attack_seconds: 0.0,
                hold_seconds: 0.0,
                decay_seconds: 0.0,
                sustain: 1.0,
                release_seconds: 0.1,
                target: AudioModulationTarget::Volume,
                combination: AudioModulationCombination::Multiply,
            }];
        });
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        let (status, handle) = kept(no_handle, |out| acacia_audio_event_get_modulator(id, 0, out));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle.id, 0);
        assert_eq!(acacia_audio_modulator_restart(Some(&handle)), StatusCode::Ok);
        assert_eq!(acacia_audio_modulator_release(Some(&handle)), StatusCode::Ok);
        assert_eq!(acacia_audio_modulator_restart(Some(&handle)), StatusCode::Ok);
        assert_eq!(acacia_audio_event_release(id), StatusCode::Ok);
        assert_eq!(
            acacia_audio_modulator_restart(Some(&handle)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_modulator_release(Some(&handle)),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}
