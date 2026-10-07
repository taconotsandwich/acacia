use super::*;
use crate::voice::time_stretch::{
    PreparedTimeStretch, mapping::SourceFrame, processor::InputFrame,
};

fn prepared(samples: &[f32]) -> Box<PreparedTimeStretch> {
    let mut processor = PreparedTimeStretch::new(
        TimeStretchOptions {
            tempo: 0.7,
            transpose_semitones: 3.7,
            quality: TimeStretchQuality::LowLatency,
        },
        2,
        48000,
    );
    processor.fill(173, None, |cursor, frame| {
        let start = *cursor;
        frame.copy_from_slice(&samples[*cursor as usize * 2..][..2]);
        *cursor += 1;
        InputFrame::Frame {
            position: SourceFrame {
                start: start as f64,
                end: *cursor as f64,
                advanced: 1.0,
                ..Default::default()
            },
        }
    });
    Box::new(processor)
}

#[test]
fn command_capture_restores_prepared_time_stretch_pcm_and_source_mapping() {
    let mut run = Run::new();
    let samples = streams::pcm(4096, 2);
    let processor = prepared(&samples);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::PlayVoice {
            voice_id: VoiceId(17),
            source: crate::voice::source::VoiceSource::Buffer,
            clip_data: samples.into(),
            clip_sample_rate: 48000,
            clip_channels: 2,
            start: VoiceStart {
                time_stretch: Some(processor),
                looping: true,
                playback_rate: 0.93,
                ..Default::default()
            },
        })
        .unwrap();
    for frames in [31, 511, 177] {
        run.render(frames);
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    assert_eq!(replay(log.clone(), &[1, 13, 199]), run.samples);
    let mut missing = log.clone();
    let RecordedAudioCommand::Playback { playback } = &mut missing.commands[0].command else {
        panic!()
    };
    assert!(
        playback
            .start
            .time_stretch
            .as_mut()
            .unwrap()
            .snapshot
            .take()
            .is_some()
    );
    assert_ne!(replay(missing, &[1, 13, 199]), run.samples);
    for fault in 0..3 {
        let mut invalid = log.clone();
        let RecordedAudioCommand::Playback { playback } = &mut invalid.commands[0].command else {
            panic!()
        };
        let stretch = playback.start.time_stretch.as_mut().unwrap();
        match fault {
            0 => {
                stretch.snapshot.as_mut().unwrap().pop();
            }
            1 => stretch.options.tempo = 1.3,
            2 => stretch.options.quality = TimeStretchQuality::HighQuality,
            _ => unreachable!(),
        }
        let mut replay = AudioCommandReplay::new(invalid, &crate::AudioMemory::default()).unwrap();
        let mut output = [99.0; 64];
        assert!(replay.render(&mut output).is_err());
        assert!(output.iter().all(|sample| *sample == 0.0));
    }
}

#[test]
fn command_capture_bounds_prepared_time_stretch_state_without_losing_live_installation() {
    let mut run = Run::new();
    let source = AudioClip::buffered(
        streams::pcm(4096, 2).into(),
        48000,
        2,
        4096,
        4096.0 / 48000.0,
    );
    let voice = run.audio.play(&source, &Default::default()).unwrap();
    run.render(31);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_payload_bytes: 1024,
            ..Default::default()
        })
        .unwrap();
    let processor = prepared(&streams::pcm(4096, 2));
    run.audio
        .try_send(AudioCommand::SetVoiceTimeStretch {
            voice_id: voice,
            options: processor.options,
            prepared: Some(processor),
        })
        .unwrap();
    run.render(61);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.missed_commands, 1);
    assert_eq!(log.status.payload_bytes, 0);
    assert!(
        run.mixer
            .active_voices
            .get(&voice)
            .unwrap()
            .time_stretch
            .is_some()
    );
    assert!(AudioCommandReplay::new(log, &crate::AudioMemory::default()).is_err());
}
