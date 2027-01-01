use crate::config::{AudioMasterConfig, AudioMixerSettings};
use crate::mixer::MixerEngine;
use crate::{AudioCommand, AudioHdrConfig, AudioHdrReleaseMode, VoiceStart};
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_voice::voice::source::VoiceSource;
use std::sync::Arc;

/// Lowers what passes -12 dB to a quarter of its excess, at once.
const WINDOW: AudioHdrConfig = AudioHdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: AudioHdrReleaseMode::Exponential,
};

/// Two 64-frame stereo blocks of one voice on a master bus with `hdr`.
fn render(hdr: Option<AudioHdrConfig>, volume: f32) -> Vec<f32> {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings {
        buffer_size: 64,
        master: AudioMasterConfig {
            hdr,
            ..Default::default()
        },
        ..Default::default()
    });
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([0.125; 256]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                volume,
                ..Default::default()
            },
        })
        .unwrap();
    let mut output = vec![0.0; 2 * 128];
    for block in output.chunks_mut(2 * 64) {
        engine.render(block, 64, 2, 48_000);
        engine.advance_clock(64);
    }
    output
}

/// A full-scale voice passes the threshold by 12 dB, so the window takes 9 dB
/// off it: across the first hop of the first block, then for the rest.
#[test]
fn a_loud_voice_ducks_under_its_bus_window_from_the_first_hop() {
    let reduced = 10.0_f32.powf(-9.0 / 20.0);
    let windowed = render(Some(WINDOW), 1.0);
    let dry = render(None, 1.0);
    assert!(dry[0] > 0.0);
    assert_eq!(windowed[..2], dry[..2]);
    for frame in 1..32 {
        let gain = windowed[2 * frame] / dry[2 * frame];
        assert!(gain < 1.0 && gain > reduced, "frame {frame}: {gain}");
    }
    for frame in 32..128 {
        let expected = dry[2 * frame] * reduced;
        assert!((windowed[2 * frame] - expected).abs() < 1e-6, "frame {frame}");
    }
}

/// The level a window reads is the voice's own control gain, so a voice whose
/// volume keeps it under the threshold passes untouched.
#[test]
fn a_voice_held_under_the_threshold_by_its_volume_passes_its_window() {
    assert_eq!(render(Some(WINDOW), 0.25), render(None, 0.25));
}
