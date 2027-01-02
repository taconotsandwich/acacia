use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use std::sync::Arc;

use crate::AudioState;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};

fn playing_voice() -> (AudioState, crossbeam_channel::Receiver<AudioCommand>, AudioVoiceId) {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let data: Arc<[f32]> = vec![0.0f32; 48_000].into();
    let clip = AudioClip::buffered(data, 48_000, 1, 48_000, 1.0);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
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
        Err(AudioError::InvalidParameter { name: "seconds", .. })
    ));
    assert!(matches!(
        audio.seek(voice, 2.0),
        Err(AudioError::SeekOutOfRange {
            requested: 96_000,
            total: 48_000,
        })
    ));
    assert!(matches!(
        audio.seek(AudioVoiceId::from_raw(999), 0.0),
        Err(AudioError::InvalidParameter { name: "voice", .. })
    ));
    assert!(matches!(
        audio.set_loop_region(AudioVoiceId::from_raw(999), None),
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

    let reversed = std::ops::Range { start: 200, end: 100 };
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
            looping, loop_region, ..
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

#[cfg(feature = "wav")]
mod streamed {
    use super::*;
    use acacia_audio_core::AudioCodec;
    use crossbeam_channel::Receiver;
    use std::ops::Range;
    use std::path::PathBuf;

    const FRAMES: u64 = 48_000;

    fn streamed_clip() -> AudioClip {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
        for frame in 0..FRAMES {
            writer.write_sample(frame as f32 / FRAMES as f32).unwrap();
        }
        writer.finalize().unwrap();
        acacia_audio_core::engine::streaming_encoded_clip(
            PathBuf::new(),
            AudioCodec::Wav,
            bytes.into_inner().into(),
            48_000,
            1,
            FRAMES,
            FRAMES as f64 / 48_000.0,
        )
    }

    /// The play command comes back as well: dropping it releases its stream
    /// handle, which hands the stream slot back to the worker.
    fn streaming_voice(config: AudioMixerSettings) -> (AudioState, Receiver<AudioCommand>, AudioVoiceId, AudioCommand) {
        let (sender, receiver) = crossbeam_channel::bounded(8);
        let mut audio = AudioState::new(sender, &config);
        let voice = audio.play(&streamed_clip(), &AudioPlayOptions::default()).unwrap();
        let play = receiver.recv().unwrap();
        assert!(matches!(play, AudioCommand::PlayStream { .. }));
        (audio, receiver, voice, play)
    }

    struct Replacement {
        start_frame: u64,
        looping: bool,
        loop_region: Option<Range<u64>>,
        offset_seconds: f64,
        has_release: bool,
    }

    fn replacement(command: &AudioCommand) -> Replacement {
        match command {
            AudioCommand::ReplaceStream {
                start_frame,
                looping,
                loop_region,
                offset_seconds,
                release,
                ..
            } => Replacement {
                start_frame: *start_frame,
                looping: *looping,
                loop_region: loop_region.clone(),
                offset_seconds: *offset_seconds,
                has_release: release.is_some(),
            },
            _ => panic!("expected a stream replacement"),
        }
    }

    fn loop_flag(command: AudioCommand) -> (bool, Option<Range<u64>>) {
        match command {
            AudioCommand::SetVoiceLoop {
                looping, loop_region, ..
            } => (looping, loop_region),
            _ => panic!("expected a loop flag change"),
        }
    }

    #[test]
    fn seek_on_a_streamed_voice_reopens_the_decoder_and_reports_the_clip_offset() {
        let (mut audio, receiver, voice, _play) = streaming_voice(AudioMixerSettings::default());

        audio.seek(voice, 0.25).unwrap();

        let sent = replacement(&receiver.recv().unwrap());
        assert_eq!(sent.start_frame, 0);
        assert!(!sent.looping);
        assert_eq!(sent.loop_region, None);
        assert_eq!(sent.offset_seconds, 0.25);
        assert!(!sent.has_release);
        let mirrored = audio
            .voice_pool
            .virtual_voices
            .iter()
            .find(|virtual_voice| virtual_voice.id == voice)
            .unwrap();
        assert_eq!(mirrored.playback_position, 12_000);
    }

    #[test]
    fn loop_changes_on_a_streamed_voice_reopen_only_when_the_decoder_must_move() {
        let (mut audio, receiver, voice, _play) = streaming_voice(AudioMixerSettings::default());

        // A region needs a decoder that loops it and prefetches the outro.
        audio.set_loop_region(voice, Some(100..200)).unwrap();
        let sent = replacement(&receiver.recv().unwrap());
        assert_eq!(sent.start_frame, 0);
        assert!(sent.looping);
        assert_eq!(sent.loop_region, Some(100..200));
        assert_eq!(sent.offset_seconds, 0.0);
        assert!(sent.has_release);
        assert!(audio.voice_looping(voice));
        assert_eq!(audio.voice_loop_region(voice), Some(100..200));

        // Leaving the loop keeps the open ring and plays on into the outro.
        audio.set_looping(voice, false).unwrap();
        assert_eq!(loop_flag(receiver.recv().unwrap()), (false, Some(100..200)));
        assert!(!audio.voice_looping(voice));

        // Looping again needs the decoder back inside the region.
        audio.set_looping(voice, true).unwrap();
        let sent = replacement(&receiver.recv().unwrap());
        assert!(sent.looping);
        assert_eq!(sent.loop_region, Some(100..200));
        assert!(sent.has_release);

        audio.set_loop_region(voice, None).unwrap();
        assert_eq!(loop_flag(receiver.recv().unwrap()), (false, None));
        assert!(!audio.voice_looping(voice));
        assert_eq!(audio.voice_loop_region(voice), None);

        // Looping a whole streamed clip gives the decoder the clip as region.
        audio.set_looping(voice, true).unwrap();
        let sent = replacement(&receiver.recv().unwrap());
        assert!(sent.looping);
        assert_eq!(sent.loop_region, Some(0..FRAMES));
        assert!(!sent.has_release);
        assert_eq!(audio.voice_loop_region(voice), Some(0..FRAMES));
    }

    #[test]
    fn seeking_past_a_looped_region_wraps_by_the_region_length() {
        let (mut audio, receiver, voice, _play) = streaming_voice(AudioMixerSettings::default());
        audio.set_loop_region(voice, Some(1_000..3_000)).unwrap();
        replacement(&receiver.recv().unwrap());

        audio.seek(voice, 0.1).unwrap();

        let sent = replacement(&receiver.recv().unwrap());
        assert_eq!(sent.start_frame, 2_800);
        assert!(sent.looping);
        assert_eq!(sent.loop_region, Some(1_000..3_000));
        assert_eq!(sent.offset_seconds, 0.0);
    }

    #[test]
    fn a_second_seek_before_the_swap_runs_out_of_stream_slots() {
        let config = AudioMixerSettings {
            max_stream_voices: 1,
            ..AudioMixerSettings::default()
        };
        let (mut audio, receiver, voice, _play) = streaming_voice(config);

        audio.seek(voice, 0.25).unwrap();
        let first = receiver.recv().unwrap();
        replacement(&first);

        assert!(matches!(audio.seek(voice, 0.5), Err(AudioError::NoVoiceSlot)));
        assert!(receiver.try_recv().is_err());
    }
}
