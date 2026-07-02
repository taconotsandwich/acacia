
use acacia_ecs::world::World;

use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

use super::*;

fn setup_world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
    let mut world = World::new();
    let (tx, rx) = crossbeam_channel::unbounded();
    world.insert_resource(AudioState {
        command_tx: tx,
        voice_pool: acacia_audio::VoicePool::new(64),
        tracked_audio_sources: std::collections::HashMap::new(),
    });
    (world, rx)
}

#[test]
fn voice_stop_sends_command() {
    let (mut world, rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_voice_stop(42, 100);
    assert_eq!(status, StatusCode::Ok);
    let cmd = rx.try_recv().unwrap();
    assert!(matches!(
        cmd,
        AudioCommand::StopVoice {
            voice_id: VoiceId(42),
            fade_ms: 100
        }
    ));
    clear_world_ptr();
}

#[test]
fn voice_pause_sends_command() {
    let (mut world, rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_voice_pause(7);
    assert_eq!(status, StatusCode::Ok);
    let cmd = rx.try_recv().unwrap();
    assert!(matches!(
        cmd,
        AudioCommand::PauseVoice {
            voice_id: VoiceId(7)
        }
    ));
    clear_world_ptr();
}

#[test]
fn voice_resume_sends_command() {
    let (mut world, rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_voice_resume(7);
    assert_eq!(status, StatusCode::Ok);
    let cmd = rx.try_recv().unwrap();
    assert!(matches!(
        cmd,
        AudioCommand::ResumeVoice {
            voice_id: VoiceId(7)
        }
    ));
    clear_world_ptr();
}

#[test]
fn voice_set_volume_sends_command() {
    let (mut world, rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_voice_set_volume(5, 0.75);
    assert_eq!(status, StatusCode::Ok);
    let cmd = rx.try_recv().unwrap();
    assert!(matches!(
        cmd,
        AudioCommand::SetVoiceVolume {
            voice_id: VoiceId(5),
            ..
        }
    ));
    clear_world_ptr();
}

#[test]
fn voice_set_pitch_sends_command() {
    let (mut world, rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let status = acacia_audio_voice_set_pitch(5, 1.5);
    assert_eq!(status, StatusCode::Ok);
    let cmd = rx.try_recv().unwrap();
    assert!(matches!(
        cmd,
        AudioCommand::SetVoicePitch {
            voice_id: VoiceId(5),
            ..
        }
    ));
    clear_world_ptr();
}

#[test]
fn voice_is_finished_not_found_returns_two() {
    let (mut world, _rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_audio_voice_is_finished(999), 2);
    clear_world_ptr();
}

#[test]
fn voice_is_finished_active_returns_false() {
    let (mut world, _rx) = setup_world();
    set_world_ptr(&mut world as *mut World);

    // Allocate a voice through the pool
    with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        let voice = acacia_audio::VirtualVoice {
            id: VoiceId(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            priority: 128,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: acacia_audio::AttenuationModel::Linear,
            state: VoiceState::Playing,
            bus: acacia_audio::BusId(1),
            playback_position: 0,
        };
        state.voice_pool.allocate(voice);
    });

    assert_eq!(acacia_audio_voice_is_finished(0), 0);
    clear_world_ptr();
}

#[test]
fn no_world_voice_stop_returns_error() {
    clear_world_ptr();
    assert_eq!(acacia_audio_voice_stop(1, 0), StatusCode::InternalError);
}

#[test]
fn no_world_voice_is_finished_returns_not_found() {
    clear_world_ptr();
    assert_eq!(acacia_audio_voice_is_finished(1), 2);
}

#[test]
fn voice_get_volume_returns_value() {
    let (mut world, _rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let allocated_id = with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        let voice = acacia_audio::VirtualVoice {
            id: VoiceId(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 0.75,
            pitch: 1.0,
            pan: 0.0,
            priority: 128,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: acacia_audio::AttenuationModel::Linear,
            state: VoiceState::Playing,
            bus: acacia_audio::BusId(1),
            playback_position: 0,
        };
        state.voice_pool.allocate(voice)
    })
    .unwrap()
    .unwrap();
    assert!((acacia_audio_voice_get_volume(allocated_id.0) - 0.75).abs() < f32::EPSILON);
    clear_world_ptr();
}

#[test]
fn voice_get_volume_not_found_returns_nan() {
    let (mut world, _rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    assert!(acacia_audio_voice_get_volume(999).is_nan());
    clear_world_ptr();
}

#[test]
fn voice_not_found_returns_2() {
    let (mut world, _rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let result = acacia_audio_voice_is_finished(12345);
    assert_eq!(result, 2);
    clear_world_ptr();
}

#[test]
fn send_error_returns_internal_error() {
    let mut world = World::new();
    let (tx, rx) = crossbeam_channel::unbounded();
    world.insert_resource(AudioState {
        command_tx: tx,
        voice_pool: acacia_audio::VoicePool::new(64),
        tracked_audio_sources: std::collections::HashMap::new(),
    });
    drop(rx);

    set_world_ptr(&mut world as *mut World);

    let status = acacia_audio_voice_stop(1, 0);
    assert_eq!(status, StatusCode::InternalError);

    let status = acacia_audio_voice_pause(1);
    assert_eq!(status, StatusCode::InternalError);

    let status = acacia_audio_voice_resume(1);
    assert_eq!(status, StatusCode::InternalError);

    let status = acacia_audio_voice_set_volume(1, 0.5);
    assert_eq!(status, StatusCode::InternalError);

    let status = acacia_audio_voice_set_pitch(1, 1.5);
    assert_eq!(status, StatusCode::InternalError);

    clear_world_ptr();
}

#[test]
fn voice_get_pitch_returns_value() {
    let (mut world, _rx) = setup_world();
    set_world_ptr(&mut world as *mut World);
    let allocated_id = with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        let voice = acacia_audio::VirtualVoice {
            id: VoiceId(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            pitch: 2.0,
            pan: 0.0,
            priority: 128,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: acacia_audio::AttenuationModel::Linear,
            state: VoiceState::Playing,
            bus: acacia_audio::BusId(1),
            playback_position: 0,
        };
        state.voice_pool.allocate(voice)
    })
    .unwrap()
    .unwrap();
    assert!((acacia_audio_voice_get_pitch(allocated_id.0) - 2.0).abs() < f32::EPSILON);
    clear_world_ptr();
}
