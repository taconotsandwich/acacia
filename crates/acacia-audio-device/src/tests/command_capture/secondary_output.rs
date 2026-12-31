use super::*;
use crate::AudioMixer;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::schema::output::SecondaryOutputConfig;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

/// A secondary rides an existing bus tap, so capture needs no new record.
#[test]
fn a_secondary_output_leaves_command_capture_complete() {
    let mut run = Run::new();
    let config = AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        ..Default::default()
    };
    let mut mixer = AudioMixer::new(run.audio.mixer_parts(), &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .open_secondary_reader(
            &mut mixer,
            &SecondaryOutputConfig {
                name: "radio".into(),
                bus: "Master".into(),
                device: None,
                backend: None,
                volume_db: 0.0,
            },
        )
        .unwrap();
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    for frames in [37, 9, 23, 131] {
        run.render(frames);
    }
    let mut read = vec![0.0; 200 * 2];
    assert_eq!(run.audio.read_secondary_output("radio", &mut read).unwrap(), 200);
    assert_eq!(read, run.samples);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(replay(log, &[41, 7]), run.samples);
}
