use crate::config::AudioMixerSettings;
use crate::mixer::MixerEngine;
use crate::{AudioCommand, VoiceStart};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioMemory, AudioVoiceId};
use acacia_audio_voice::voice::monitor::{AudioVoiceMonitor, AudioVoiceMonitorInternal};
use acacia_audio_voice::voice::source::VoiceSource;
use std::sync::Arc;

/// Half tape speed from 1.5 s into a 2 s clip at 1 kHz: 64 output frames play
/// 32 source frames, and each frame reports its own half frame of progress.
#[test]
fn a_slowed_tape_late_in_its_clip_reports_progress_frame_by_frame() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings {
        sample_rate: 1_000,
        buffer_size: 64,
        ..Default::default()
    });
    let monitor = AudioVoiceMonitor::new(&[1.25, 1.51], 1_000, 1.5, 0.0, &AudioMemory::default()).unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from(vec![0.5; 2_000]),
            clip_sample_rate: 1_000,
            clip_channels: 1,
            start: VoiceStart {
                start_frame: 1_500,
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::SetVoiceTapeSpeed {
            voice_id: AudioVoiceId::from_raw(1),
            speed: 0.5,
            ramp: AudioFade::IMMEDIATE,
        })
        .unwrap();
    let mut output = [0.0; 2 * 64];
    engine.render(&mut output, 64, 2, 1_000);
    assert_eq!(monitor.position_seconds(), 1.532);
    assert!((monitor.played_seconds() - 0.032).abs() < 1e-12);
    let marker = monitor.read_marker().unwrap();
    assert_eq!((marker.index, marker.dsp_sample), (1, 20));
    assert!(monitor.read_marker().is_none());
}
