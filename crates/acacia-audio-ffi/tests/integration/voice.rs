//! Voice control: the commands each entry point sends and the sentinels the
//! getters return when the voice is gone.

use acacia_audio::{
    Audio, AudioAttenuationMode, AudioBusId, AudioCommand, AudioFade, AudioPlaybackState, AudioVoiceId, VirtualVoice,
    engine::AudioState,
};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::{
    acacia_audio_voice_get_playback_rate, acacia_audio_voice_get_volume, acacia_audio_voice_is_finished,
    acacia_audio_voice_pause, acacia_audio_voice_resume, acacia_audio_voice_set_playback_rate,
    acacia_audio_voice_set_volume, acacia_audio_voice_stop,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use glam::Vec3;

use super::support::voice_world;

fn virtual_voice(volume: f32, playback_rate: f32) -> VirtualVoice {
    VirtualVoice {
        id: AudioVoiceId::from_raw(0),
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        volume,
        playback_rate,
        pan: 0.0,
        priority: 128,
        protected: false,
        min_distance: 1.0,
        max_distance: 100.0,
        attenuation_model: acacia_audio::PreparedAttenuation::copy(
            &AudioAttenuationMode::Linear,
            &acacia_audio::AudioMemory::default(),
        )
        .unwrap(),
        state: AudioPlaybackState::Playing,
        bus: AudioBusId::from_raw(1),
        playback_position: 0,
    }
}

#[test]
fn voice_stop_sends_command() {
    let (mut world, rx) = voice_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_voice_stop(42, 100, 2);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        let AudioCommand::StopVoice { voice_id, fade } = cmd else {
            panic!("expected StopVoice command");
        };
        assert_eq!(voice_id, AudioVoiceId::from_raw(42));
        assert_eq!(fade, AudioFade::ease_out(0.1));
    })
    .expect("no world is bound");
}

#[test]
fn voice_pause_sends_command() {
    let (mut world, rx) = voice_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_voice_pause(7);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::PauseVoice {
                voice_id
            } if voice_id == AudioVoiceId::from_raw(7)
        ));
    })
    .expect("no world is bound");
}

#[test]
fn voice_resume_sends_command() {
    let (mut world, rx) = voice_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_voice_resume(7);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::ResumeVoice {
                voice_id
            } if voice_id == AudioVoiceId::from_raw(7)
        ));
    })
    .expect("no world is bound");
}

#[test]
fn voice_set_volume_sends_command() {
    let (mut world, rx) = voice_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_voice_set_volume(5, 0.75, 200, 1);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        let AudioCommand::SetVoiceVolume { voice_id, volume, fade } = cmd else {
            panic!("expected SetVoiceVolume command");
        };
        assert_eq!(voice_id, AudioVoiceId::from_raw(5));
        assert!((volume - 0.75).abs() < f32::EPSILON);
        assert_eq!(fade, AudioFade::ease_in(0.2));
    })
    .expect("no world is bound");
}

#[test]
fn voice_set_playback_rate_sends_command() {
    let (mut world, rx) = voice_world();
    enter_world(&mut world, |_| {
        let status = acacia_audio_voice_set_playback_rate(5, 1.5);
        assert_eq!(status, StatusCode::Ok);
        let cmd = rx.try_recv().unwrap();
        assert!(matches!(
            cmd,
            AudioCommand::SetVoicePlaybackRate {
                voice_id,
                ..
            } if voice_id == AudioVoiceId::from_raw(5)
        ));
    })
    .expect("no world is bound");
}

#[test]
fn voice_is_finished_not_found_returns_two() {
    let (mut world, _rx) = voice_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_voice_is_finished(999), 2);
    })
    .expect("no world is bound");
}

#[test]
fn voice_is_finished_active_returns_false() {
    let (mut world, _rx) = voice_world();
    enter_world(&mut world, |_| {
        // Allocate a voice through the pool
        with_world_mut(|world| {
            let mut audio = world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state.voice_pool.allocate(virtual_voice(1.0, 1.0)).unwrap();
        });

        assert_eq!(acacia_audio_voice_is_finished(0), 0);
    })
    .expect("no world is bound");
}

#[test]
fn no_world_voice_stop_returns_error() {
    assert_eq!(acacia_audio_voice_stop(1, 0, 0), StatusCode::InternalError);
}

#[test]
fn no_world_voice_is_finished_returns_not_found() {
    assert_eq!(acacia_audio_voice_is_finished(1), 2);
}

#[test]
fn voice_get_volume_returns_value() {
    let (mut world, _rx) = voice_world();
    enter_world(&mut world, |_| {
        let allocated_id = with_world_mut(|world| {
            let mut audio = world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state.voice_pool.allocate(virtual_voice(0.75, 1.0))
        })
        .unwrap()
        .unwrap();
        assert!((acacia_audio_voice_get_volume(allocated_id.raw()) - 0.75).abs() < f32::EPSILON);
    })
    .expect("no world is bound");
}

#[test]
fn voice_get_volume_not_found_returns_nan() {
    let (mut world, _rx) = voice_world();
    enter_world(&mut world, |_| {
        assert!(acacia_audio_voice_get_volume(999).is_nan());
        assert!(acacia_audio_ffi::acacia_audio_voice_get_position(999).is_nan());
    })
    .expect("no world is bound");
}

#[test]
fn voice_not_found_returns_2() {
    let (mut world, _rx) = voice_world();
    enter_world(&mut world, |_| {
        let result = acacia_audio_voice_is_finished(12345);
        assert_eq!(result, 2);
    })
    .expect("no world is bound");
}

#[test]
fn disconnected_queue_returns_pool_full() {
    let (mut world, rx) = voice_world();
    drop(rx);

    enter_world(&mut world, |_| {
        let status = acacia_audio_voice_stop(1, 0, 0);
        assert_eq!(status, StatusCode::PoolFull);

        let status = acacia_audio_voice_pause(1);
        assert_eq!(status, StatusCode::PoolFull);

        let status = acacia_audio_voice_resume(1);
        assert_eq!(status, StatusCode::PoolFull);

        let status = acacia_audio_voice_set_volume(1, 0.5, 0, 0);
        assert_eq!(status, StatusCode::PoolFull);

        let status = acacia_audio_voice_set_playback_rate(1, 1.5);
        assert_eq!(status, StatusCode::PoolFull);
    })
    .expect("no world is bound");
}

#[test]
fn voice_get_playback_rate_returns_value() {
    let (mut world, _rx) = voice_world();
    enter_world(&mut world, |_| {
        let allocated_id = with_world_mut(|world| {
            let mut audio = world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state.voice_pool.allocate(virtual_voice(1.0, 2.0))
        })
        .unwrap()
        .unwrap();
        assert!((acacia_audio_voice_get_playback_rate(allocated_id.raw()) - 2.0).abs() < f32::EPSILON);
    })
    .expect("no world is bound");
}
