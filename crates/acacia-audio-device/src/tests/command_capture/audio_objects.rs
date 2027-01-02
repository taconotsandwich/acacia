use super::*;
use crate::AudioMixer;
use crate::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::schema::output::AudioObjectConfig;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_core::Vector3;

fn positioned(priority: u8) -> AudioPlayOptions {
    AudioPlayOptions {
        looping: true,
        priority: acacia_audio_core::AudioPriority::new(priority),
        placement: Some(acacia_audio_mixer::state::options::AudioPlacement::At3D(Vector3::new(
            1.0, 0.0, 1.0,
        ))),
        ..Default::default()
    }
}

/// Folding and promoting swap a voice's spatializer, and a recording has to bring
/// that back at the same sample whatever blocks the replay renders in.
#[test]
fn folding_and_promotion_replay_at_any_block_size() {
    let mut run = Run::new();
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let first = run.audio.play(&clip(), &positioned(200)).unwrap();
    let second = run.audio.play(&clip(), &positioned(100)).unwrap();
    let third = run.audio.play(&clip(), &positioned(50)).unwrap();
    run.audio
        .set_audio_objects(
            &mixer,
            &AudioObjectConfig {
                bus: "Master".into(),
                max_objects: 2,
                fallback: acacia_audio_spatial::spatial::spatializer::AudioSpatializer::PANNING,
            },
        )
        .unwrap();
    run.audio.service_audio_objects();
    assert_eq!(run.audio.audio_objects(), [first, second]);
    assert_eq!(run.audio.folded_audio_objects().collect::<Vec<_>>(), [third]);
    for frames in [37, 9, 23] {
        run.render(frames);
    }
    run.audio.stop(first, AudioFade::default()).unwrap();
    run.render(131);
    run.audio.service_audio_objects();
    assert_eq!(run.audio.audio_objects(), [second, third]);
    assert_eq!(run.audio.folded_audio_objects().count(), 0);
    for frames in [64, 256] {
        run.render(frames);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let folds = log
        .commands
        .iter()
        .filter(|record| matches!(record.command, RecordedAudioCommand::Output { .. }))
        .count();
    assert_eq!(folds, 2, "one fold and one promotion");
    assert_eq!(replay(log, &[41, 7]), run.samples);
}

/// The promotion in a recording carries the spatializer the voice named. With no
/// default set, a voice sent back to the default would record no spatializer at all.
#[cfg(feature = "hrtf")]
#[test]
fn a_named_spatializer_returns_after_a_fold_in_replay() {
    let mut run = Run::new();
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let top = run.audio.play(&clip(), &positioned(200)).unwrap();
    let named = AudioPlayOptions {
        spatializer: Some(acacia_audio_spatial::AudioSpatializer::new("hrtf")),
        ..positioned(50)
    };
    let low = run.audio.play(&clip(), &named).unwrap();
    run.audio
        .set_audio_objects(
            &mixer,
            &AudioObjectConfig {
                bus: "Master".into(),
                max_objects: 1,
                fallback: acacia_audio_spatial::spatial::spatializer::AudioSpatializer::PANNING,
            },
        )
        .unwrap();
    run.audio.service_audio_objects();
    assert_eq!(run.audio.folded_audio_objects().collect::<Vec<_>>(), [low]);
    for frames in [37, 9, 23] {
        run.render(frames);
    }
    run.audio.stop(top, AudioFade::default()).unwrap();
    run.render(131);
    run.audio.service_audio_objects();
    assert_eq!(run.audio.folded_audio_objects().count(), 0);
    for frames in [64, 256] {
        run.render(frames);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let swaps: Vec<acacia_audio_spatial::spatial::spatializer::AudioSpatializer> = log
        .commands
        .iter()
        .filter_map(|record| match &record.command {
            RecordedAudioCommand::Output { command } => {
                let saved = serde_json::to_value(command).unwrap();
                serde_json::from_value(saved["spatializer"]["kind"].clone()).ok()
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        swaps,
        [
            acacia_audio_spatial::spatial::spatializer::AudioSpatializer::PANNING,
            acacia_audio_spatial::spatial::spatializer::AudioSpatializer::HRTF
        ]
    );
    assert_eq!(replay(log, &[41, 7]), run.samples);
}
