use super::*;
use acacia_audio_clock::AudioEffect;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioEffectTargetKind;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::clock::automation::control::AudioAutomationTargetInternal;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator, voice::preset::AudioPreset,
};

fn add(h: &mut Harness, config: AudioEffectConfig) -> AudioEffect {
    if h.target(0).is_bus() {
        h.mixer.add_effect(AudioBusId::MASTER, &config)
    } else {
        h.audio.add_effect(h.voice, &config)
    }
    .unwrap()
}

fn position(h: &Harness, effect: AudioEffect) -> Option<usize> {
    if matches!(effect.target_kind(), AudioEffectTargetKind::Bus(_)) {
        h.mixer.effect_position(effect)
    } else {
        h.audio.effect_position(effect)
    }
}

fn move_to(h: &mut Harness, effect: AudioEffect, position: usize) -> Result<(), AudioError> {
    if matches!(effect.target_kind(), AudioEffectTargetKind::Bus(_)) {
        h.mixer.move_effect(effect, position)
    } else {
        h.audio.move_effect(effect, position)
    }
}

fn remove(h: &mut Harness, effect: AudioEffect) {
    if matches!(effect.target_kind(), AudioEffectTargetKind::Bus(_)) {
        h.mixer.remove_effect(effect)
    } else {
        h.audio.remove_effect(effect)
    }
    .unwrap();
}

#[test]
fn effect_order_changes_audio_without_changing_handle_or_bypass() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let gain = h.effect;
        let distortion = add(
            &mut h,
            AudioEffectConfig::Distortion {
                drive_db: 20.0,
                mix: 1.0,
                output_db: 0.0,
            },
        );
        let before = h.sample();
        assert_eq!(position(&h, gain), Some(0));
        assert_eq!(position(&h, distortion), Some(1));
        move_to(&mut h, gain, 1).unwrap();
        let after = h.sample();
        assert!((before - after).abs() > 0.1, "{before} {after}");
        assert_eq!(position(&h, gain), Some(1));
        assert_eq!(position(&h, distortion), Some(0));
        let queried = if bus {
            h.mixer.effect_handle(AudioBusId::MASTER, gain.slot())
        } else {
            h.audio.effect_handle(h.voice, gain.slot())
        };
        assert_eq!(queried, Some(gain));
        h.bypass(true);
        let bypassed = h.sample();
        move_to(&mut h, gain, 0).unwrap();
        assert_eq!(h.sample(), bypassed);
        h.bypass(false);
        assert_eq!(h.sample(), before);
        h.set(0, 0.0);
        assert_eq!(h.sample(), bypassed);
    }
}

#[test]
fn effect_order_preserves_delay_history_and_moves_without_callback_memory_operations() {
    for bus in [false, true] {
        let mut samples = [0.0; 16];
        samples[0] = 1.0;
        let mut h = Harness::new(
            bus,
            AudioEffectConfig::Delay {
                time_ms: 4.0,
                feedback: 0.0,
                mix: 1.0,
            },
            &samples,
            true,
        );
        let delay = h.effect;
        let gain = add(&mut h, AudioEffectConfig::Gain { gain_db: -6.0206 });
        let mut output = [0.0; 2];
        h.render(&mut output);
        assert_eq!(output, [0.0; 2]);
        move_to(&mut h, gain, 0).unwrap();
        let mut output = [0.0; 6];
        h.render(&mut output);
        assert_eq!(output, [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        assert_eq!(position(&h, delay), Some(1));
        assert_eq!(position(&h, gain), Some(0));
    }
}

#[test]
fn effect_order_reuses_storage_by_appending_and_rejects_stale_or_invalid_moves() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let first = h.effect;
        let second = add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
        let third = add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
        move_to(&mut h, third, 0).unwrap();
        assert_eq!(
            [position(&h, first), position(&h, second), position(&h, third)],
            [Some(1), Some(2), Some(0)]
        );
        assert!(move_to(&mut h, first, 3).is_err());
        assert!(move_to(&mut h, first, usize::MAX).is_err());
        remove(&mut h, first);
        let replacement = add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
        assert_eq!(replacement.slot(), first.slot());
        assert_ne!(replacement.generation(), first.generation());
        assert_eq!(position(&h, first), None);
        assert!(move_to(&mut h, first, 0).is_err());
        assert_eq!(
            [position(&h, third), position(&h, second), position(&h, replacement)],
            [Some(0), Some(1), Some(2)]
        );
        assert!((h.sample() - 0.1).abs() < 1e-6);
    }
}

#[test]
fn effect_order_queue_rejection_preserves_the_accepted_processing_order() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let first = h.effect;
        let second = add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
        while h.audio.set_volume(h.voice, 1.0, AudioFade::IMMEDIATE).is_ok() {}
        assert!(matches!(move_to(&mut h, first, 1), Err(AudioError::CommandQueueFull)));
        assert_eq!(position(&h, first), Some(0));
        assert_eq!(position(&h, second), Some(1));
        h.sample();
        move_to(&mut h, first, 1).unwrap();
        h.sample();
        assert_eq!(position(&h, first), Some(1));
        assert_eq!(position(&h, second), Some(0));
    }
}

#[test]
fn effect_order_keeps_clock_automation_and_modulator_phase_on_the_original_effect() {
    let modulator = |slot| AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 250.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::EffectParameter {
            slot,
            parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
            amount: 4.0,
        },
        combination: AudioModulationCombination::Add,
    };
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        if bus {
            add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
            h.mixer
                .set_modulator(AudioBusId::MASTER, 0, Some(modulator(h.effect.slot())))
                .unwrap();
        } else {
            h.audio
                .apply_preset(
                    h.voice,
                    &AudioPreset {
                        effects: vec![
                            AudioEffectConfig::Gain { gain_db: 3.0 }.into(),
                            AudioEffectConfig::Gain { gain_db: 0.0 }.into(),
                        ],
                        modulators: vec![Some(modulator(0))],
                        ..Default::default()
                    },
                )
                .unwrap();
            h.effect = h.audio.effect_handle(h.voice, 0).unwrap();
        }
        let effect = h.effect;
        let points = [point(0, -12.0), point(20, 8.0)];
        let curve = h.schedule(0, &points).unwrap();
        for frame in 0..9 {
            if frame == 3 {
                move_to(&mut h, effect, 1).unwrap();
            }
            if frame == 7 {
                move_to(&mut h, effect, 0).unwrap();
            }
            let offset = (frame % 4) as f32;
            assert!((h.sample() - 0.1 * db(-12.0 + frame as f32 + offset)).abs() < 1e-6);
        }
        assert_eq!(h.points(curve).unwrap(), &points);
        h.cancel(curve).unwrap();
        if bus {
            h.mixer.set_modulator(AudioBusId::MASTER, 0, None).unwrap();
            assert!((h.sample() - 0.1 * db(3.0)).abs() < 1e-6);
        } else {
            assert!((h.sample() - 0.1 * db(4.0)).abs() < 1e-6);
        }
    }
}

#[test]
fn effect_order_preserves_snapshot_restore_and_replacement_position() {
    let mut h = Harness::gain(true);
    let gain = h.effect;
    add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
    h.mixer
        .register_snapshot(
            &AudioSnapshot::new("quiet")
                .with_priority(1)
                .with_bus_volumes(vec![])
                .with_effect_params(vec![("Master".into(), gain.slot() as u8, 0, -12.0)])
                .with_fade_in_seconds(0.0)
                .with_fade_out_seconds(0.0),
        )
        .unwrap();
    h.mixer.activate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    move_to(&mut h, gain, 1).unwrap();
    assert!((h.sample() - 0.1 * db(-12.0)).abs() < 1e-6);
    h.set(0, -3.0);
    h.mixer.deactivate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert!((h.sample() - 0.1 * db(-3.0)).abs() < 1e-6);
    h.mixer
        .set_effect(
            AudioBusId::MASTER,
            gain.slot(),
            Some(&AudioEffectConfig::Gain { gain_db: -6.0 }),
        )
        .unwrap();
    let replacement = h.mixer.effect_handle(AudioBusId::MASTER, gain.slot()).unwrap();
    assert_eq!(position(&h, replacement), Some(1));
    assert_eq!(position(&h, gain), None);
    assert!((h.sample() - 0.1 * db(-6.0)).abs() < 1e-6);
}

#[test]
fn effect_order_preset_installation_resets_order_and_retires_old_handles() {
    let mut h = Harness::gain(false);
    let old = h.effect;
    add(&mut h, AudioEffectConfig::Gain { gain_db: 0.0 });
    move_to(&mut h, old, 1).unwrap();
    h.sample();
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                effects: vec![
                    AudioEffectConfig::Gain { gain_db: -6.0 }.into(),
                    AudioEffectConfig::Gain { gain_db: 0.0 }.into(),
                ],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(h.audio.effect_position(old), None);
    for slot in 0..2 {
        let effect = h.audio.effect_handle(h.voice, slot).unwrap();
        assert_eq!(h.audio.effect_position(effect), Some(slot));
    }
    assert!((h.sample() - 0.1 * db(-6.0)).abs() < 1e-6);
    assert!(h.engine.drain_reclaims() > 0);
}
