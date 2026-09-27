use crate::test_allocation::{MemoryOperations, measure_memory_operations};
use crate::*;

fn preset(gain: f32) -> VoicePreset {
    VoicePreset {
        effects: vec![EffectPreset {
            effect: DspEffectConfig::Gain { gain_db: 0.0 },
            parameters: vec![(0, gain)],
            bypass: false,
        }],
        sends: vec![VoiceSend {
            bus: BusId(0),
            level: 0.5,
            tap: SendTap::PostFader,
        }],
    }
}

fn clip() -> AudioClip {
    AudioClip::buffered(std::sync::Arc::from([1.0; 4]), 1_000, 1, 4, 0.004)
}

#[test]
fn playback_presets_are_installed_before_the_first_sample_and_replace_atomically() {
    let config = AudioConfig {
        sample_rate: 1_000,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let voice = audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                preset: Some(preset(-6.0206)),
                ..Default::default()
            },
        )
        .unwrap();
    let old = audio.effect_handle(voice, 0).unwrap();
    assert_eq!(audio.effect_param(old, 0), Some(-6.0206));
    let start = rx.recv().unwrap();
    assert!(rx.is_empty(), "a preset starts in one command");
    let mut output = [0.0; 4];
    let operations = measure_memory_operations(|| {
        engine.apply_command(start).unwrap();
        engine.render(&mut output, 4, 1, 1_000);
    });
    assert_eq!(
        operations,
        MemoryOperations {
            allocations: 0,
            deallocations: 0
        }
    );
    for sample in output {
        assert!((sample - 0.75).abs() < 1e-5);
    }
    audio.apply_preset(voice, &preset(-12.0412)).unwrap();
    assert!(audio.effect(old).is_none());
    let replacement = audio.effect_handle(voice, 0).unwrap();
    assert_ne!(old.generation, replacement.generation);
    assert!(matches!(
        audio.apply_preset(voice, &VoicePreset::default()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(audio.effect_param(replacement, 0), Some(-12.0412));
    let command = rx.recv().unwrap();
    let operations = measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
        engine.render(&mut output, 4, 1, 1_000);
    });
    assert_eq!(
        operations,
        MemoryOperations {
            allocations: 0,
            deallocations: 0
        }
    );
    for sample in output {
        assert!((sample - 0.375).abs() < 1e-5);
    }
    assert_eq!(engine.drain_reclaims(), 1);
    audio.apply_preset(voice, &VoicePreset::default()).unwrap();
    engine.apply_command(rx.recv().unwrap()).unwrap();
    engine.render(&mut output, 4, 1, 1_000);
    assert_eq!(output, [1.0; 4]);
    assert_eq!(audio.effect_count(voice).unwrap(), 0);
    assert_eq!(
        audio
            .send_level(voice, BusId(0), SendTap::PostFader)
            .unwrap(),
        0.0
    );
}

#[test]
fn rejected_presets_leave_playback_and_effect_handles_untouched() {
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &AudioConfig::default());
    let voice = audio
        .play(
            &clip(),
            &PlayOptions {
                preset: Some(preset(-6.0)),
                ..Default::default()
            },
        )
        .unwrap();
    rx.recv().unwrap();
    let handle = audio.effect_handle(voice, 0).unwrap();
    for invalid in [
        VoicePreset {
            effects: vec![DspEffectConfig::Gain { gain_db: 0.0 }.into(); 9],
            ..Default::default()
        },
        VoicePreset {
            effects: vec![EffectPreset {
                effect: DspEffectConfig::Gain { gain_db: 0.0 },
                parameters: vec![(999, 0.0)],
                bypass: false,
            }],
            ..Default::default()
        },
        preset(f32::NAN),
        VoicePreset {
            sends: vec![VoiceSend {
                bus: BusId(999),
                level: 1.0,
                tap: SendTap::PreFader,
            }],
            ..Default::default()
        },
    ] {
        assert!(audio.apply_preset(voice, &invalid).is_err());
        assert!(
            audio
                .play(
                    &clip(),
                    &PlayOptions {
                        preset: Some(invalid),
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert_eq!(audio.effect_param(handle, 0), Some(-6.0));
        assert!(rx.is_empty());
    }
}
