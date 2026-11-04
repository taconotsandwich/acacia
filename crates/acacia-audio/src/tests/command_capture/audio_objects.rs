use super::*;
use crate::AudioObjectConfig;

fn positioned(priority: u8) -> PlayOptions {
    PlayOptions {
        looping: true,
        priority,
        placement: Some(crate::Placement::At3D(glam::Vec3::new(1.0, 0.0, 1.0))),
        ..Default::default()
    }
}

/// Folding and promoting swap a voice's spatializer, and a recording has to bring
/// that back at the same sample whatever blocks the replay renders in.
#[test]
fn folding_and_promotion_replay_at_any_block_size() {
    let mut run = Run::new();
    let config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mixer = AudioMixer::new(&run.audio, &config).unwrap();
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
                fallback: crate::Spatializer::Panning,
            },
        )
        .unwrap();
    run.audio.service_audio_objects();
    assert_eq!(run.audio.audio_objects(), [first, second]);
    assert_eq!(
        run.audio.folded_audio_objects().collect::<Vec<_>>(),
        [third]
    );
    for frames in [37, 9, 23] {
        run.render(frames);
    }
    run.audio.stop(first, Fade::default()).unwrap();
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
