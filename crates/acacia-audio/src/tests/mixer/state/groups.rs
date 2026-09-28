use super::*;
use crate::command::VoiceGroup;
use crate::voice::group::GroupStart;
use crate::voice::stream::{StreamingVoiceProducer, streaming_voice_with_latency};

fn group(
    start_at: Option<u64>,
) -> (
    AudioCommand,
    StreamingVoiceProducer,
    Arc<GroupStart>,
    [crate::VoiceMonitor; 2],
) {
    let (producer, stream) = streaming_voice_with_latency(48_000, 1, 100).unwrap();
    let gate = Arc::new(GroupStart::new(vec![stream.priming_signal()]));
    let monitors = std::array::from_fn(|_| crate::VoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0));
    let commands = vec![
        Some(AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: vec![0.25; 4_800].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                start_at: start_at.map(Into::into),
                pan: -1.0,
                monitor: Some(monitors[0].clone()),
                ..Default::default()
            },
        }),
        Some(AudioCommand::PlayStream {
            voice_id: VoiceId(2),
            stream,
            release: None,
            start: VoiceStart {
                start_at: start_at.map(Into::into),
                pan: 1.0,
                monitor: Some(monitors[1].clone()),
                ..Default::default()
            },
        }),
    ]
    .into_boxed_slice();
    (
        AudioCommand::PlayGroup(VoiceGroup {
            commands,
            start: Arc::clone(&gate),
        }),
        producer,
        gate,
        monitors,
    )
}

fn render(engine: &mut MixerEngine, frames: usize) -> Vec<f32> {
    let mut output = vec![0.0; frames * 2];
    let operations = crate::test_allocation::measure_memory_operations(|| {
        engine.render(&mut output, frames, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    engine.advance_clock(frames as u64);
    output
}

#[test]
fn mixed_group_waits_for_stream_priming_without_advancing_buffered_layers_or_markers() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let (command, mut producer, gate, monitors) = group(Some(100));
    let operations = crate::test_allocation::measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    producer.write_interleaved(&[0.5; 400]);
    assert!(render(&mut engine, 300).iter().all(|value| *value == 0.0));
    assert_eq!(gate.sample(), None);
    for monitor in &monitors {
        assert_eq!(monitor.read().state, crate::PlaybackState::Scheduled);
        assert_eq!(monitor.position_seconds(), 0.0);
        assert!(monitor.poll_marker().is_none());
    }
    producer.write_interleaved(&[0.5; 1_000]);
    let output = render(&mut engine, 100);
    assert!(
        output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| (frame[0] - 0.25).abs() < 1e-6 && (frame[1] - 0.5).abs() < 1e-6)
    );
    assert_eq!(gate.sample(), Some(300));
    for monitor in &monitors {
        assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 300);
        assert!((monitor.position_seconds() - 100.0 / 48_000.0).abs() < 1e-8);
    }
}

#[test]
fn a_waiting_group_keeps_commands_responsive_and_cancels_on_fade_stop() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let (command, _producer, gate, monitors) = group(None);
    engine.apply_command(command).unwrap();
    assert!(render(&mut engine, 100).iter().all(|value| *value == 0.0));
    engine
        .apply_command(AudioCommand::SetMasterVolume { volume: 0.25 })
        .unwrap();
    assert_eq!(engine.master_volume, 0.25);
    engine
        .apply_command(AudioCommand::StopVoice {
            voice_id: VoiceId(1),
            fade: Fade::linear(0.5),
        })
        .unwrap();
    assert!(render(&mut engine, 1).iter().all(|value| *value == 0.0));
    assert!(gate.cancelled());
    assert!(engine.active_voices.is_empty());
    assert!(
        monitors
            .iter()
            .all(|monitor| monitor.read().state == crate::PlaybackState::Stopped)
    );
    engine.drain_reclaims();
}

#[test]
fn cancelling_a_scheduled_member_cancels_every_member_before_the_future_start() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let (command, _producer, gate, _) = group(Some(10_000));
    engine.apply_command(command).unwrap();
    engine
        .apply_command(AudioCommand::StopVoice {
            voice_id: VoiceId(1),
            fade: Fade::NONE,
        })
        .unwrap();
    render(&mut engine, 1);
    assert!(gate.cancelled());
    assert!(engine.scheduled_voices.is_empty());
    assert!(engine.active_voices.is_empty());
}

#[test]
fn a_rejected_member_cancels_the_group_without_partial_audio() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig {
        physical_voices: 1,
        ..Default::default()
    });
    let (command, mut producer, gate, _) = group(None);
    producer.write_interleaved(&[0.5; 1_400]);
    engine.apply_command(command).unwrap();
    assert!(render(&mut engine, 32).iter().all(|value| *value == 0.0));
    assert!(gate.cancelled());
    assert!(engine.active_voices.is_empty());
}

#[test]
fn stopping_one_member_after_the_group_starts_keeps_other_members_playing() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let (command, mut producer, gate, _) = group(None);
    producer.write_interleaved(&[0.5; 1_400]);
    engine.apply_command(command).unwrap();
    render(&mut engine, 32);
    engine
        .apply_command(AudioCommand::StopVoice {
            voice_id: VoiceId(1),
            fade: Fade::NONE,
        })
        .unwrap();
    let output = render(&mut engine, 32);
    assert!(
        output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0].abs() < 1e-6 && (frame[1] - 0.5).abs() < 1e-6)
    );
    assert!(!gate.cancelled());
}
