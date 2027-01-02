use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::preset::AudioPreset;

fn options() -> acacia_audio_mixer_control::preset::PresetPlayOptions {
    acacia_audio_mixer_control::preset::PresetPlayOptions {
        options: AudioPlayOptions {
            looping: true,
            ..Default::default()
        },
        preset: Some(AudioPreset {
            effects: vec![
                AudioEffectConfig::ConvolutionReverb {
                    ir: "room".into(),
                    mix: 1.0,
                    gain_db: 0.0,
                }
                .into(),
            ],
            ..Default::default()
        }),
    }
}

fn impulse() -> acacia_loader::Handle<AudioClip> {
    let handle = acacia_loader::Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(std::sync::Arc::from([0.5, 0.25]), 48_000, 1, 2, 2.0 / 48_000.0),
    );
    handle
}

#[test]
fn command_capture_replays_initial_preset_waits_and_checkpoints_without_advancing_sources() {
    for checkpoint in [false, true] {
        let mut run = Run::new();
        let mut capture = (!checkpoint).then(|| run.audio.capture_commands(Default::default()).unwrap());
        let voice = run.audio.play(&clip(), &options()).unwrap();
        run.render(37);
        assert!(run.samples.iter().all(|sample| *sample == 0.0));
        if checkpoint {
            capture = Some(run.audio.capture_commands(Default::default()).unwrap());
            run.samples.clear();
        }
        run.render(17);
        assert_eq!(run.audio.voice_monitor(voice).unwrap().played_seconds(), 0.0);
        let room = impulse();
        run.audio.update_impulse_responses(|_| Ok(room.clone()));
        run.render(513);
        run.render(1000);
        let capture = capture.unwrap();
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert!(run.samples.iter().any(|sample| sample.abs() > 0.001));
        assert_eq!(replay(log, &[1, 103, 257]), run.samples);
    }
}

#[test]
fn command_capture_replays_failed_initial_preset_retirement() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&clip(), &options()).unwrap();
    run.render(37);
    run.audio
        .update_impulse_responses(|_| Err(AudioError::Decode("missing room".into())));
    run.render(17);
    run.audio
        .update_impulse_responses(|_| panic!("retirement needs no asset lookup"));
    run.render(53);
    assert!(run.audio.voice_monitor(voice).unwrap().read().state.is_terminal());
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(run.samples.iter().all(|sample| *sample == 0.0));
    assert_eq!(replay(log, &[3, 27]), run.samples);
}
