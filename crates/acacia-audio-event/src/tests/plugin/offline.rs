use acacia_app::App;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_loader::AssetLoaderPlugin;

use crate::AudioPlugin;
use acacia_audio_clock::{AudioClock, AudioFade};
use acacia_audio_core::{AudioClip, AudioRenderState, AudioVoiceId};
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::{
    command::AudioCommand, command::VoiceStart, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::voice::source::VoiceSource;

#[cfg(feature = "wav")]
#[path = "offline/streams.rs"]
mod streams;

fn offline_app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        sample_rate: 48_000,
        buffer_size: 256,
        ..AudioMixerSettings::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    app
}

/// Queue a tenth of a second of a mono ramp on the master bus.
fn play_ramp(app: &App) {
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: (0..4800).map(|frame| (frame % 50) as f32 / 100.0).collect(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart::default(),
        })
        .expect("room in the queue");
}

#[test]
fn an_offline_render_mixes_the_queued_voices_and_moves_the_clock() {
    let app = offline_app();
    play_ramp(&app);

    let output = AudioState::of(&app.world.resource::<Audio>()).render(1000).unwrap();
    assert_eq!(output.len(), 2000, "interleaved stereo");
    assert!(output.iter().any(|&sample| sample != 0.0));
    assert_eq!(app.world.resource::<AudioClock>().dsp().current_samples(), 1000);

    app.world.resource::<AudioClock>().dsp().set_paused(true);
    let silence = AudioState::of(&app.world.resource::<Audio>()).render(1000).unwrap();
    assert_eq!(silence.len(), 2000);
    assert!(silence.iter().all(|&sample| sample == 0.0));
    assert_eq!(app.world.resource::<AudioClock>().dsp().current_samples(), 1000);
}

#[test]
fn pausing_before_the_first_manual_render_does_not_start_playback() {
    let app = offline_app();
    play_ramp(&app);
    app.world.resource::<AudioClock>().dsp().set_paused(true);
    let output = AudioState::of(&app.world.resource::<Audio>()).render(17).unwrap();
    assert_eq!(output, [0.0; 34]);
    assert!(app.world.resource::<AudioClock>().dsp().is_paused());
    assert_eq!(app.world.resource::<AudioClock>().dsp().current_samples(), 0);
    app.world.resource::<AudioClock>().dsp().set_paused(false);
    let output = AudioState::of(&app.world.resource::<Audio>()).render(17).unwrap();
    assert!(output.iter().any(|sample| sample.abs() > 0.0));
    assert_eq!(app.world.resource::<AudioClock>().dsp().current_samples(), 17);
}

#[test]
fn manual_render_applies_more_than_one_realtime_command_batch_before_mixing() {
    let app = offline_app();
    play_ramp(&app);
    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    for _ in 0..300 {
        state.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
    }
    state.try_send(AudioCommand::SetMasterVolume { volume: 0.0 }).unwrap();
    drop(state_audio);
    let output = AudioState::of(&app.world.resource::<Audio>()).render(17).unwrap();
    assert_eq!(output, [0.0; 34]);
    assert_eq!(app.world.resource::<AudioClock>().dsp().current_samples(), 17);
}

#[test]
fn an_update_forgets_a_voice_that_its_late_command_drain_stopped() {
    let mut app = offline_app();
    let clip = AudioClip::buffered(vec![0.25; 256].into(), 48_000, 1, 256, 256.0 / 48_000.0);
    let mut audio = app.world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    let voice = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    state.stop(voice, AudioFade::IMMEDIATE).unwrap();
    let monitor = state.voice_monitor(voice).expect("a voice just played is tracked");
    assert_eq!(monitor.read().state, AudioRenderState::Pending);

    app.update();

    assert_eq!(monitor.read().state, AudioRenderState::Stopped);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .voice_monitor(voice)
            .is_none()
    );
}

#[cfg(feature = "wav")]
#[test]
fn an_offline_render_is_captured_to_a_file() {
    use acacia_audio_core::AudioBusId;
    use acacia_audio_device::AudioMixer;
    use acacia_audio_mixer::mixer::capture::AudioCaptureOptions;
    use acacia_audio_pcm::AudioCaptureFormat;

    let mut app = offline_app();
    play_ramp(&app);
    let path = std::env::temp_dir().join(format!("acacia-offline-{}.wav", std::process::id()));
    let options = AudioCaptureOptions {
        format: AudioCaptureFormat::Float32,
        ..Default::default()
    };
    app.world
        .resource_mut::<AudioMixer>()
        .start_capture(AudioBusId::MASTER, &path, &options)
        .unwrap();

    let mut expected = Vec::new();
    for _ in 0..3 {
        expected.extend(AudioState::of(&app.world.resource::<Audio>()).render(1000).unwrap());
    }
    let status = app
        .world
        .resource_mut::<AudioMixer>()
        .stop_capture(AudioBusId::MASTER)
        .unwrap()
        .expect("the capture that ran");
    assert_eq!((status.frames, status.dropped_frames), (3000, 0));
    assert!(status.finished && status.error.is_none(), "{status:?}");

    let mut reader = hound::WavReader::open(&path).unwrap();
    let samples: Vec<f32> = reader.samples::<f32>().map(|sample| sample.unwrap()).collect();
    let _ = std::fs::remove_file(&path);
    assert!(expected.iter().any(|&sample| sample != 0.0));
    assert_eq!(samples, expected);
}
