//! Mixer bus volume, mute and pause.

use acacia_audio::ffi::{
    FFI_ERROR_BOOL, acacia_audio_mixer_get_bus_muted, acacia_audio_mixer_get_bus_volume,
    acacia_audio_mixer_set_bus_muted, acacia_audio_mixer_set_bus_volume,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::mixer_world;

#[test]
fn bus_volume_set_and_get() {
    let (mut world, rx) = mixer_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_mixer_set_bus_volume(1, 0.5, 200, 3);
        assert_eq!(status, StatusCode::Ok);
        assert!((acacia_audio_mixer_get_bus_volume(1) - 0.5).abs() < 1e-6);
        let acacia_audio::AudioCommand::SetBusVolume { fade, .. } = rx.try_recv().unwrap() else {
            panic!("expected bus fade");
        };
        assert_eq!(fade, acacia_audio::Fade::s_curve(0.2));
        assert_eq!(
            acacia_audio_mixer_set_bus_volume(1, 0.0, 200, 255),
            StatusCode::InvalidArgument
        );
        assert!(rx.try_recv().is_err());
        assert!((acacia_audio_mixer_get_bus_volume(1) - 0.5).abs() < 1e-6);
    })
    .expect("no world is bound");
}

#[test]
fn bus_mute_set_and_get() {
    let (mut world, _rx) = mixer_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_get_bus_muted(1), 0);
        let status = acacia_audio_mixer_set_bus_muted(1, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_get_bus_muted(1), 1);
    })
    .expect("no world is bound");
}

#[test]
fn no_world_bus_getters_return_error_sentinels() {
    assert!(acacia_audio_mixer_get_bus_volume(0).is_nan());
    assert_eq!(acacia_audio_mixer_get_bus_muted(0), FFI_ERROR_BOOL);
}

#[test]
fn disconnected_queue_returns_pool_full() {
    let (mut world, rx) = mixer_world();
    drop(rx);

    enter_world(&mut world, |_| {
        let status = acacia_audio_mixer_set_bus_volume(1, 0.5, 0, 0);
        assert_eq!(status, StatusCode::PoolFull);

        let status = acacia_audio_mixer_set_bus_muted(1, 1);
        assert_eq!(status, StatusCode::PoolFull);
    })
    .expect("no world is bound");
}
