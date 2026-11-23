use super::*;
use acacia_audio_core::channels::ChannelMixMatrix;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::command_capture::RecordedAudioCommand;

#[test]
fn command_capture_replays_live_matrix_replacements_with_unchanged_recorded_values() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&clip(), &Default::default()).unwrap();
    run.render(31);
    let matrix = ChannelMixMatrix::new(1, 2, vec![-0.5, 1.5]).unwrap();
    run.audio
        .set_voice_mix_matrix(voice, Some(&matrix))
        .unwrap();
    run.render(97);
    run.audio.set_voice_mix_matrix(voice, None).unwrap();
    run.render(47);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    let values: Vec<_> = log
        .commands
        .iter()
        .filter_map(|entry| {
            if let RecordedAudioCommand::SetVoiceMixMatrix { matrix, .. } = &entry.command {
                Some(matrix.clone())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(values, vec![Some(matrix), None]);
    assert_eq!(replay(log, &[1, 13, 71]), run.samples);
}

#[test]
fn replay_matrix_commands_admit_transferred_storage_and_release_on_drop() {
    let run = Run::new();
    let mut context = voice_history::context(&run);
    let memory = context.graphs.memory.clone();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let make = || RecordedAudioCommand::SetVoiceMixMatrix {
        voice_id: VoiceId(7),
        matrix: Some(ChannelMixMatrix::new(2, 2, vec![1.0, 0.0, 0.0, 1.0]).unwrap()),
    };
    let layout = SpeakerLayout::stereo();
    assert!(matches!(
        make()
            .rehost::<RuntimeHost>()
            .prepare(&layout, 48000, &mut context),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    let command = make()
        .rehost::<RuntimeHost>()
        .prepare(&layout, 48000, &mut context)
        .unwrap();
    assert!(memory.usage(None).reserved_bytes > retained);
    let AudioCommand::SetVoiceMixMatrix {
        matrix: Some(matrix),
        ..
    } = &command
    else {
        panic!()
    };
    assert_eq!(matrix.gains(), &[1.0, 0.0, 0.0, 1.0]);
    drop(command);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
}
