//! Global audio state: master volume, pause, speed of sound and DSP time.

use acacia_audio::ffi::{
    acacia_audio_get_dsp_time, acacia_audio_get_master_volume, acacia_audio_get_paused,
    acacia_audio_get_speed_of_sound, acacia_audio_play, acacia_audio_set_master_volume,
    acacia_audio_set_paused, acacia_audio_set_speed_of_sound, FFI_ERROR_BOOL,
};
use acacia_audio::AudioCommand;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;

use super::support::{audio_world, make_audio_handle};

#[test]
fn master_volume_default() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_audio_get_master_volume(), 1.0);
    clear_world_ptr();
}

#[test]
fn master_volume_set_and_get() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_set_master_volume(0.5);
    assert_eq!(status, StatusCode::Ok);
    assert!((acacia_audio_get_master_volume() - 0.5).abs() < 1e-6);
    clear_world_ptr();
}

#[test]
fn paused_default_false() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_audio_get_paused(), 0);
    clear_world_ptr();
}

#[test]
fn paused_set_and_get() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_set_paused(1);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(acacia_audio_get_paused(), 1);
    clear_world_ptr();
}

#[test]
fn speed_of_sound_default() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    assert!((acacia_audio_get_speed_of_sound() - 343.0).abs() < 1e-6);
    clear_world_ptr();
}

#[test]
fn speed_of_sound_set_and_get() {
    let (mut world, rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_set_speed_of_sound(330.0);
    assert_eq!(status, StatusCode::Ok);
    assert!((acacia_audio_get_speed_of_sound() - 330.0).abs() < 1e-6);

    // The value is also forwarded to the mixer so the doppler shift uses it.
    let mut saw_command = false;
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::SetSpeedOfSound { speed } = cmd {
            assert!((speed - 330.0).abs() < 1e-6);
            saw_command = true;
        }
    }
    assert!(
        saw_command,
        "set_speed_of_sound should send a mixer command"
    );
    clear_world_ptr();
}

#[test]
fn dsp_time_default() {
    let (mut world, _rx) = audio_world();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_audio_get_dsp_time(), 0.0);
    clear_world_ptr();
}

#[test]
fn no_world_getters_return_error_sentinels() {
    clear_world_ptr();
    assert!(acacia_audio_get_master_volume().is_nan());
    assert_eq!(acacia_audio_get_paused(), FFI_ERROR_BOOL);
    assert!(acacia_audio_get_speed_of_sound().is_nan());
    assert!(acacia_audio_get_dsp_time().is_nan());
}

#[test]
fn no_world_set_returns_error() {
    clear_world_ptr();
    assert_eq!(
        acacia_audio_set_master_volume(0.5),
        StatusCode::InternalError
    );
    assert_eq!(acacia_audio_set_paused(1), StatusCode::InternalError);
    assert_eq!(
        acacia_audio_set_speed_of_sound(330.0),
        StatusCode::InternalError
    );
}

#[test]
fn send_error_returns_internal_error() {
    let (mut world, rx) = audio_world();
    drop(rx);

    set_world_ptr(&mut world as *mut World);

    let status = acacia_audio_set_master_volume(0.5);
    assert_eq!(status, StatusCode::InternalError);

    let status = acacia_audio_set_paused(1);
    assert_eq!(status, StatusCode::InternalError);

    let handle = make_audio_handle();
    let mut voice_id: u32 = 0;
    let status = unsafe { acacia_audio_play(handle, std::ptr::null(), &mut voice_id) };
    assert_eq!(status, StatusCode::InternalError);

    clear_world_ptr();
}
