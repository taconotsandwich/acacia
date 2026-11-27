use super::*;
use acacia_audio_ffi::ffi_types::{FfiAudioModulator, FfiAudioModulatorHandle};

#[test]
fn event_modulator_ffi_restarts_and_releases_live_handles() {
    let (mut world, _rx) = audio_world();
    let events = AudioEvents::new(&world.resource::<AudioState>(), 512, 0x6163_6163_6961).unwrap();
    world.insert_resource(events);
    let input = FfiAudioModulator {
        seed: 0,
        kind: 2,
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
        min: 0.0,
        max: 0.0,
        rate_hz: 0.0,
        phase: 0.0,
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        sustain: 1.0,
        release: 0.1,
    };
    let no_handle = FfiAudioModulatorHandle {
        id: 0,
        owner: 0,
        kind: 0,
        slot: 0,
    };
    enter_world(&mut world, |_| {
        let definition = asset();
        let id = create(definition);
        release_asset_handle(definition).unwrap();
        let (status, handle) = kept(no_handle, |out| {
            acacia_audio_event_set_modulator(id, 0, Some(&input), out)
        });
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_audio_modulator_restart(Some(&handle)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_modulator_release(Some(&handle)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_modulator_restart(Some(&handle)),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_modulator_remove(Some(&handle)), StatusCode::Ok);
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
