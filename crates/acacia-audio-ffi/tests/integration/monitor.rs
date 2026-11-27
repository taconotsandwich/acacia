use acacia_app::App;
use acacia_audio::{
    AudioClip, AudioConfig, AudioPlugin, AudioState, PlayOptions, PlaybackState, Waveform,
};
use acacia_audio_ffi::ffi_types::{FfiAudioVoiceMarker, FfiAudioVoiceStatus};
use acacia_audio_ffi::*;
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::{StatusCode, abi::Out, ffi::world_ptr::enter_world};

use super::support::{kept, written};

const BLANK: FfiAudioVoiceStatus = FfiAudioVoiceStatus {
    dsp_sample: 0,
    position_seconds: 0.0,
    played_seconds: 0.0,
    dropped_markers: 0,
    state: 0,
    sustaining: 0,
};

fn read(handle: u64) -> FfiAudioVoiceStatus {
    let (status, out) = kept(BLANK, |out| acacia_audio_voice_monitor_read(handle, out));
    assert_eq!(status, StatusCode::Ok);
    out
}

#[test]
fn native_voice_state_and_retained_monitor_follow_virtual_promotion() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        physical_voices: 1,
        virtual_voices: 3,
        ..Default::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    let clip = AudioClip::generated(Waveform::Sine, 440.0, 1.0, 48_000);
    let audio = app.world.resource_mut::<AudioState>();
    let low = audio
        .play(
            &clip,
            &PlayOptions {
                priority: 1,
                ..Default::default()
            },
        )
        .unwrap();
    let high = audio
        .play(
            &clip,
            &PlayOptions {
                priority: 255,
                ..Default::default()
            },
        )
        .unwrap();
    let handle = enter_world(&mut app.world, |scope| {
        let handle = written(|out| acacia_audio_voice_monitor_acquire(low.0, out)).unwrap();
        scope.with_mut(|world| world.resource::<AudioState>().render(16).unwrap());
        assert_eq!(acacia_audio_voice_get_state(low.0), 4);
        assert_eq!(read(handle).state, PlaybackState::Virtualized as u8);
        assert_eq!(read(handle).position_seconds, 16.0 / 48_000.0);
        scope.with_mut(|world| {
            world
                .resource_mut::<AudioState>()
                .stop(high, acacia_audio::Fade::NONE)
                .unwrap();
            world.resource::<AudioState>().render(16).unwrap();
        });
        assert_eq!(acacia_audio_voice_get_state(low.0), 1);
        assert_eq!(read(handle).state, PlaybackState::Playing as u8);
        assert_eq!(read(handle).position_seconds, 32.0 / 48_000.0);
        handle
    })
    .expect("no world is bound");
    assert_eq!(acacia_audio_voice_monitor_release(handle), StatusCode::Ok);
}

#[test]
fn retained_monitors_keep_final_progress_and_markers_after_reconciliation() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    let clip = AudioClip::generated(Waveform::Sine, 440.0, 0.002, 48_000);
    let voice = app
        .world
        .resource_mut::<AudioState>()
        .play(
            &clip,
            &PlayOptions {
                marker_positions: vec![0.0, 0.001],
                ..Default::default()
            },
        )
        .unwrap();
    let (first, second) = enter_world(&mut app.world, |scope| {
        let first = written(|out| acacia_audio_voice_monitor_acquire(voice.0, out)).unwrap();
        let second = written(|out| acacia_audio_voice_monitor_acquire(voice.0, out)).unwrap();
        assert_ne!(first, second);
        assert_eq!(read(first).state, PlaybackState::Pending as u8);
        scope.with_mut(|world| {
            world.resource::<AudioState>().render(128).unwrap();
            world.resource_mut::<AudioState>().reconcile_voices();
            assert!(
                world
                    .resource::<AudioState>()
                    .voice_monitor(voice)
                    .is_none()
            );
        });
        assert_eq!(
            kept(123, |out| acacia_audio_voice_monitor_acquire(voice.0, out)),
            (StatusCode::InvalidArgument, 123)
        );
        (first, second)
    })
    .expect("no world is bound");
    drop(app);

    let status = read(first);
    assert_eq!(status.state, PlaybackState::Finished as u8);
    assert!((status.position_seconds - 0.002).abs() < 1e-8);
    assert!((status.played_seconds - 0.002).abs() < 1e-8);
    assert_eq!(status.dropped_markers, 0);
    assert_eq!(status.sustaining, 0);
    assert_eq!(
        acacia_audio_voice_monitor_poll_marker(first, Out::null()),
        -1
    );
    let mut marker = FfiAudioVoiceMarker {
        dsp_sample: 0,
        index: 99,
    };
    assert_eq!(
        acacia_audio_voice_monitor_poll_marker(first, Out::from(&mut marker)),
        1
    );
    assert_eq!((marker.index, marker.dsp_sample), (0, 0));
    assert_eq!(
        acacia_audio_voice_monitor_poll_marker(second, Out::from(&mut marker)),
        1
    );
    assert_eq!((marker.index, marker.dsp_sample), (1, 48));
    assert_eq!(
        acacia_audio_voice_monitor_poll_marker(first, Out::from(&mut marker)),
        0
    );
    assert_eq!(acacia_audio_voice_monitor_release(first), StatusCode::Ok);
    assert_eq!(
        acacia_audio_voice_monitor_release(first),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        kept(BLANK, |out| acacia_audio_voice_monitor_read(first, out)).0,
        StatusCode::InvalidArgument
    );
    assert_eq!(read(second).state, PlaybackState::Finished as u8);
    assert_eq!(acacia_audio_voice_monitor_release(second), StatusCode::Ok);
}

#[test]
fn retained_monitor_reports_shutdown_and_rejects_missing_resources() {
    let (mut world, _rx) = super::support::voice_world();
    let clip = AudioClip::generated(Waveform::Sine, 440.0, 1.0, 48_000);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    let handle = enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_voice_monitor_acquire(voice.0, Out::null()),
            StatusCode::InvalidArgument
        );
        written(|out| acacia_audio_voice_monitor_acquire(voice.0, out)).unwrap()
    })
    .expect("no world is bound");
    drop(world);
    assert_eq!(read(handle).state, PlaybackState::Stopped as u8);
    assert_eq!(acacia_audio_voice_monitor_release(handle), StatusCode::Ok);
    assert_eq!(
        written(|out| acacia_audio_voice_monitor_acquire(voice.0, out)),
        Err(StatusCode::InternalError)
    );
    let mut empty = acacia_ecs::world::World::new();
    enter_world(&mut empty, |_| {
        assert_eq!(
            written(|out| acacia_audio_voice_monitor_acquire(voice.0, out)),
            Err(StatusCode::InternalError)
        );
    })
    .expect("no world is bound");
}
