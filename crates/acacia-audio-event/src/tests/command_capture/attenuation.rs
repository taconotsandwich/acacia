use super::*;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_spatial::{SpatialParams, spatial::attenuation::AttenuationModel};

fn spatial() -> SpatialParams {
    SpatialParams {
        position: glam::Vec3::Z * 5.0,
        attenuation_model: AttenuationModel::Custom {
            curve: vec![(0.0, 1.0), (10.0, 0.2), (20.0, 0.0)],
        },
        ..Default::default()
    }
}

#[test]
fn replay_spatial_commands_admit_curves_and_release_their_last_owner() {
    let run = Run::new();
    let mut context = voice_history::context(&run);
    let memory = context.graphs.memory.clone();
    let before = memory.usage(None).reserved_bytes;
    let layout = SpeakerLayout::stereo();
    for update in [false, true] {
        let make = || {
            if update {
                RecordedAudioCommand::UpdateVoice {
                    source_rotation: None,
                    voice_id: VoiceId(7),
                    listeners: Default::default(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    pan: 0.0,
                    spatial: Some(spatial()),
                }
            } else {
                RecordedAudioCommand::SetVoiceSpatial {
                    voice_id: VoiceId(7),
                    spatial: spatial(),
                }
            }
        };
        memory.set_limit(None, before).unwrap();
        assert!(matches!(
            make()
                .rehost::<RuntimeHost>()
                .prepare(&layout, 48000, &mut context),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, before);
        memory.set_limit(None, u64::MAX).unwrap();
        let command = make()
            .rehost::<RuntimeHost>()
            .prepare(&layout, 48000, &mut context)
            .unwrap();
        assert!(memory.usage(None).reserved_bytes > before);
        let prepared = match &command {
            AudioCommand::SetVoiceSpatial { spatial, .. }
            | AudioCommand::UpdateVoice {
                spatial: Some(spatial),
                ..
            } => spatial,
            _ => panic!("prepared spatial command"),
        };
        assert_eq!(prepared.attenuation_model, spatial().attenuation_model);
        drop(command);
        assert_eq!(memory.usage(None).reserved_bytes, before);
    }
}

#[test]
fn command_capture_replays_custom_attenuation_updates_with_unchanged_values() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&clip(), &Default::default()).unwrap();
    run.render(31);
    run.audio
        .try_send(AudioCommand::SetVoiceSpatial {
            voice_id: voice,
            spatial: spatial().prepare(&run.audio.memory()).unwrap(),
        })
        .unwrap();
    run.render(97);
    run.audio
        .try_send(AudioCommand::UpdateVoice {
            source_rotation: None,
            voice_id: voice,
            listeners: Default::default(),
            volume: 0.7,
            playback_rate: 1.0,
            pan: 0.2,
            spatial: Some(spatial().prepare(&run.audio.memory()).unwrap()),
        })
        .unwrap();
    run.render(47);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    let values: Vec<_> = log
        .commands
        .iter()
        .filter_map(|entry| match &entry.command {
            RecordedAudioCommand::SetVoiceSpatial { spatial, .. }
            | RecordedAudioCommand::UpdateVoice {
                spatial: Some(spatial),
                ..
            } => Some(spatial.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(values, vec![spatial(), spatial()]);
    assert_eq!(replay(log, &[1, 13, 71]), run.samples);
}
