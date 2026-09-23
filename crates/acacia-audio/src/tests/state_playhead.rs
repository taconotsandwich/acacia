use std::sync::Arc;

use crate::command::AudioCommand;
use crate::{AudioClip, AudioConfig, AudioError, AudioState, PlayOptions, VoiceId};

fn playing_voice() -> (
    AudioState,
    crossbeam_channel::Receiver<AudioCommand>,
    VoiceId,
) {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let data: Arc<[f32]> = vec![0.0f32; 48_000].into();
    let clip = AudioClip::buffered(data, 48_000, 1, 48_000, 1.0);
    let voice = audio.play(&clip, &PlayOptions::default()).unwrap();
    while receiver.try_recv().is_ok() {}
    (audio, receiver, voice)
}

#[test]
fn seek_sends_the_clip_frame_and_mirrors_the_virtual_voice() {
    let (mut audio, receiver, voice) = playing_voice();

    audio.seek(voice, 0.25).unwrap();

    match receiver.recv().unwrap() {
        AudioCommand::SeekVoice { voice_id, frame } => {
            assert_eq!(voice_id, voice);
            assert_eq!(frame, 12_000);
        }
        _ => panic!("expected a seek command"),
    }
    let mirrored = audio
        .voice_pool
        .virtual_voices
        .iter()
        .find(|virtual_voice| virtual_voice.id == voice)
        .unwrap();
    assert_eq!(mirrored.playback_position, 12_000);
}

#[test]
fn seek_rejects_bad_positions_and_unknown_voices() {
    let (mut audio, _receiver, voice) = playing_voice();

    assert!(matches!(
        audio.seek(voice, -1.0),
        Err(AudioError::InvalidParameter {
            name: "seconds",
            ..
        })
    ));
    assert!(matches!(
        audio.seek(voice, 2.0),
        Err(AudioError::SeekOutOfRange {
            requested: 96_000,
            total: 48_000,
        })
    ));
    assert!(matches!(
        audio.seek(VoiceId(999), 0.0),
        Err(AudioError::InvalidParameter { name: "voice", .. })
    ));
    assert!(matches!(
        audio.set_loop_region(VoiceId(999), None),
        Err(AudioError::InvalidParameter { name: "voice", .. })
    ));
}

#[test]
fn loop_region_and_looping_are_validated_sent_and_remembered() {
    let (mut audio, receiver, voice) = playing_voice();
    assert!(!audio.voice_looping(voice));
    assert_eq!(audio.voice_loop_region(voice), None);

    audio.set_loop_region(voice, Some(100..200)).unwrap();
    match receiver.recv().unwrap() {
        AudioCommand::SetVoiceLoop {
            voice_id,
            looping,
            loop_region,
        } => {
            assert_eq!(voice_id, voice);
            assert!(looping);
            assert_eq!(loop_region, Some(100..200));
        }
        _ => panic!("expected a loop command"),
    }
    assert!(audio.voice_looping(voice));
    assert_eq!(audio.voice_loop_region(voice), Some(100..200));

    let reversed = std::ops::Range {
        start: 200,
        end: 100,
    };
    for bad in [reversed, 0..48_001] {
        assert!(matches!(
            audio.set_loop_region(voice, Some(bad)),
            Err(AudioError::InvalidParameter {
                name: "loop region",
                ..
            })
        ));
    }
    assert!(receiver.try_recv().is_err());
    assert_eq!(audio.voice_loop_region(voice), Some(100..200));

    audio.set_looping(voice, false).unwrap();
    match receiver.recv().unwrap() {
        AudioCommand::SetVoiceLoop {
            looping,
            loop_region,
            ..
        } => {
            assert!(!looping);
            assert_eq!(loop_region, Some(100..200));
        }
        _ => panic!("expected a loop command"),
    }
    assert!(!audio.voice_looping(voice));
    assert_eq!(audio.voice_loop_region(voice), Some(100..200));

    audio.set_loop_region(voice, None).unwrap();
    receiver.recv().unwrap();
    assert!(!audio.voice_looping(voice));
    assert_eq!(audio.voice_loop_region(voice), None);
}
