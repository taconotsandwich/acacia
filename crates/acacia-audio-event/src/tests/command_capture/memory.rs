use super::*;
use acacia_audio_analysis::EnvelopeOptions;
use acacia_audio_core::clip::AudioClipData;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_effects::dsp::DspValue;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_pcm::recording::AudioRecordingOptions;

#[test]
fn replay_effect_data_updates_admit_to_the_replay_owner_before_dispatch() {
    for on_voice in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let value = DspValue::from(&[7; 16][..])
            .prepare(&run.audio.memory())
            .unwrap();
        let command = if on_voice {
            AudioCommand::SetVoiceEffectParam {
                voice_id: VoiceId(0),
                slot: 0,
                index: 0,
                value,
            }
        } else {
            AudioCommand::SetBusEffectParam {
                bus: BusId(0),
                slot: 0,
                index: 0,
                value,
            }
        };
        run.audio.try_send(command).unwrap();
        run.render(32);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        let log: AudioCommandCaptureLog =
            serde_json::from_slice(&serde_json::to_vec(&log).unwrap()).unwrap();
        let memory = AudioMemory::default();
        let mut replay = AudioCommandReplay::new(log.clone(), &memory).unwrap();
        let baseline = memory.usage(None).reserved_bytes;
        memory.set_limit(None, baseline).unwrap();
        assert!(matches!(
            replay.render(&mut [0.0; 64]),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
        assert_eq!(replay.position_frames(), 0);
        drop(replay);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(None, u64::MAX).unwrap();
        let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
        let mut output = [1.0; 64];
        assert_eq!(replay.render(&mut output).unwrap(), 32);
        assert_eq!(output, [0.0; 64]);
        drop(replay);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

fn captured_envelope(initial: bool) -> (AudioCommandCaptureLog, Vec<f32>) {
    let mut run = Run::new();
    let mut control = AudioMixer::new(run.audio.mixer_parts(), &AudioConfig::default()).unwrap();
    if initial {
        control
            .start_envelope(BusId(0), &EnvelopeOptions::default())
            .unwrap();
        run.render(64);
        run.samples.clear();
    }
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    if !initial {
        control
            .start_envelope(BusId(0), &EnvelopeOptions::default())
            .unwrap();
    }
    run.audio.play(&clip(), &PlayOptions::default()).unwrap();
    run.render(32);
    capture.stop();
    (capture.snapshot(), run.samples)
}

#[test]
fn replay_buffer_admission_uses_the_supplied_owner_and_rolls_back_rejected_creation() {
    let (log, expected) = captured_envelope(false);
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    assert!(matches!(
        AudioCommandReplay::new(log.clone(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), u64::MAX)
        .unwrap();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        AudioCommandReplay::new(log.clone(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let mut first = AudioCommandReplay::new(log.clone(), &memory).unwrap();
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes > 0);
    let reserved = memory
        .usage(Some(AudioMemoryCategory::Streams))
        .reserved_bytes;
    assert!(reserved > 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), reserved)
        .unwrap();
    assert!(matches!(
        AudioCommandReplay::new(log, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Streams))
            .reserved_bytes,
        reserved
    );
    let observer = memory.clone();
    drop(memory);
    let mut actual = [0.0; 64];
    assert_eq!(first.render(&mut actual).unwrap(), 32);
    assert_eq!(actual.as_slice(), expected);
    assert!(
        observer
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes
            > 0
    );
    drop(first);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_checkpoint_analyzers_share_admission_and_release_partial_initialization() {
    let (log, expected) = captured_envelope(true);
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), 0)
        .unwrap();
    assert!(matches!(
        AudioCommandReplay::new(log.clone(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), u64::MAX)
        .unwrap();
    let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
    assert!(
        memory
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes
            > 0
    );
    let mut actual = [0.0; 64];
    assert_eq!(replay.render(&mut actual).unwrap(), 32);
    assert_eq!(actual.as_slice(), expected);
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_late_analyzer_admission_failure_stops_rendering_without_leaking_its_budget() {
    let (log, _) = captured_envelope(false);
    let memory = AudioMemory::default();
    let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
    memory
        .set_limit(Some(AudioMemoryCategory::Analysis), 0)
        .unwrap();
    assert!(matches!(
        replay.render(&mut [0.0; 64]),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(replay.position_frames(), 0);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Analysis))
            .reserved_bytes,
        0
    );
    assert!(replay.render(&mut [0.0; 64]).is_err());
    drop(replay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_recording_exports_keep_the_original_budget_until_the_clip_is_released() {
    let mut run = Run::new();
    let mut control = AudioMixer::new(run.audio.mixer_parts(), &AudioConfig::default()).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let recording = control
        .start_recording(BusId(0), AudioRecordingOptions { max_frames: 16 })
        .unwrap();
    run.audio.play(&clip(), &PlayOptions::default()).unwrap();
    run.render(32);
    let original = recording.finish();
    capture.stop();
    let log = capture.snapshot();
    let id = log
        .commands
        .iter()
        .find_map(|record| match &record.command {
            RecordedAudioCommand::Analyzer { command } => {
                command.analyzer.as_ref().map(|analyzer| analyzer.id)
            }
            _ => None,
        })
        .unwrap();
    let memory = AudioMemory::default();
    let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
    replay.render(&mut [0.0; 64]).unwrap();
    assert!(
        memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes
            > 0
    );
    let reserved = memory.usage(None).reserved_bytes;
    memory.set_limit(None, reserved).unwrap();
    let recorded = replay.take_recording(id).unwrap();
    assert_eq!(recorded.status, original.status);
    let (AudioClipData::Buffer(actual), AudioClipData::Buffer(expected)) =
        (&recorded.clip.data, &original.clip.data)
    else {
        panic!("recorded buffers")
    };
    assert_eq!(actual, expected);
    drop(replay);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Recording))
            .reserved_bytes,
        0
    );
    assert!(
        memory
            .usage(Some(AudioMemoryCategory::Samples))
            .reserved_bytes
            > 0
    );
    drop(recorded);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_buffered_and_granular_samples_admit_before_conversion_and_release_after_playback() {
    for initial in [false, true] {
        for granular in [false, true] {
            let mut run = Run::new();
            let source = clip();
            let start = |run: &mut Run| {
                let options = PlayOptions {
                    looping: !granular,
                    ..Default::default()
                };
                if granular {
                    run.audio
                        .play_granular(&source, Default::default(), &options)
                        .unwrap();
                } else {
                    run.audio.play(&source, &options).unwrap();
                }
            };
            if initial {
                start(&mut run);
                run.render(32);
                run.samples.clear();
            }
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            if !initial {
                start(&mut run);
            }
            run.render(32);
            capture.stop();
            let log = capture.snapshot();
            let memory = AudioMemory::default();
            memory
                .set_limit(Some(AudioMemoryCategory::Samples), 0)
                .unwrap();
            if initial {
                assert!(matches!(
                    AudioCommandReplay::new(log.clone(), &memory),
                    Err(AudioError::MemoryBudget {
                        category: Some(AudioMemoryCategory::Samples),
                        ..
                    })
                ));
            } else {
                let mut replay = AudioCommandReplay::new(log.clone(), &memory).unwrap();
                assert!(matches!(
                    replay.render(&mut [0.0; 64]),
                    Err(AudioError::MemoryBudget {
                        category: Some(AudioMemoryCategory::Samples),
                        ..
                    })
                ));
                assert_eq!(replay.position_frames(), 0);
            }
            assert_eq!(memory.usage(None).reserved_bytes, 0);
            memory
                .set_limit(Some(AudioMemoryCategory::Samples), u64::MAX)
                .unwrap();
            let mut replay = AudioCommandReplay::new(log, &memory).unwrap();
            let mut output = [0.0; 64];
            assert_eq!(replay.render(&mut output).unwrap(), 32);
            assert_eq!(output.as_slice(), run.samples);
            assert_eq!(memory.samples().pcm_bytes, source.sample_bytes());
            assert!(
                memory.usage(Some(AudioMemoryCategory::Samples)).peak_bytes
                    >= source.sample_bytes() * 2
            );
            drop(replay);
            assert_eq!(memory.usage(None).reserved_bytes, 0);
        }
    }
}
