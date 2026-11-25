use super::*;
use acacia_audio_clock::Fade;
use acacia_audio_clock::clock::automation::control::ClockAutomationTargetInternal;
use acacia_audio_voice::{voice::modulation::LfoWaveform, voice::modulation::ModulatorHandle};

fn constant(value: f32) -> ModulatorSource {
    ModulatorSource::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 0,
    }
}

fn install(h: &mut Harness, slot: usize, definition: Modulator) -> ModulatorHandle {
    if h.target(0).is_bus() {
        h.mixer.set_modulator(BusId(0), slot, Some(definition))
    } else {
        h.audio.set_modulator(h.voice, slot, Some(definition))
    }
    .unwrap()
    .unwrap()
}

fn definition(h: &Harness, handle: ModulatorHandle) -> Result<Modulator, AudioError> {
    if h.target(0).is_bus() {
        h.mixer.modulator(handle)
    } else {
        h.audio.modulator(handle)
    }
}

fn remove_effect(h: &mut Harness) -> Result<(), AudioError> {
    if h.target(0).is_bus() {
        h.mixer.remove_effect(h.effect)
    } else {
        h.audio.remove_effect(h.effect)
    }
}

fn add_effect(h: &mut Harness, config: DspEffectConfig) {
    h.effect = if h.target(0).is_bus() {
        h.mixer.add_effect(BusId(0), &config)
    } else {
        h.audio.add_effect(h.voice, &config)
    }
    .unwrap();
}

fn assert_retired(h: &mut Harness, handle: ModulatorHandle) {
    assert!(definition(h, handle).is_err());
    let results = if h.target(0).is_bus() {
        assert_eq!(
            h.mixer.modulator_handle(BusId(0), handle.slot()).unwrap(),
            None
        );
        [
            h.mixer.remove_modulator(handle),
            h.mixer.restart_modulator(handle),
            h.mixer.release_modulator(handle),
        ]
    } else {
        assert_eq!(
            h.audio.modulator_handle(h.voice, handle.slot()).unwrap(),
            None
        );
        [
            h.audio.remove_modulator(handle),
            h.audio.restart_modulator(handle),
            h.audio.release_modulator(handle),
        ]
    };
    assert!(results.into_iter().all(|result| result.is_err()));
}

#[test]
fn effect_modulation_lifetime_retires_on_removal_before_same_kind_reuse() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let effect = install(
            &mut h,
            0,
            Modulator::effect_parameter(0, DspEffectKind::Gain, 0, 6.0, constant(1.0)),
        );
        let volume = install(&mut h, 1, Modulator::volume(constant(0.5)));
        assert!((h.sample() - 0.05 * db(9.0)).abs() < 1e-6);
        remove_effect(&mut h).unwrap();
        assert_retired(&mut h, effect);
        assert!(definition(&h, volume).is_ok());
        add_effect(&mut h, DspEffectConfig::Gain { gain_db: 2.0 });
        assert_retired(&mut h, effect);
        assert!((h.sample() - 0.05 * db(2.0)).abs() < 1e-6);
        let replacement = install(
            &mut h,
            0,
            Modulator::effect_parameter(0, DspEffectKind::Gain, 0, 3.0, constant(1.0)),
        );
        assert_ne!(effect, replacement);
        assert!((h.sample() - 0.05 * db(5.0)).abs() < 1e-6);
    }
}

#[test]
fn effect_modulation_lifetime_bus_replacement_retires_only_bound_slots() {
    let mut h = Harness::gain(true);
    let gain = install(
        &mut h,
        0,
        Modulator::effect_parameter(0, DspEffectKind::Gain, 0, 6.0, constant(1.0)),
    );
    let pan = install(
        &mut h,
        1,
        Modulator::effect_parameter(0, DspEffectKind::Pan, 0, 0.5, constant(1.0)),
    );
    h.sample();
    h.mixer
        .set_effect(BusId(0), 0, Some(&DspEffectConfig::Gain { gain_db: 2.0 }))
        .unwrap();
    assert_retired(&mut h, gain);
    assert!(definition(&h, pan).is_ok());
    assert!((h.sample() - 0.1 * db(2.0)).abs() < 1e-6);
    h.mixer
        .set_effect(BusId(0), 0, Some(&DspEffectConfig::Pan { pan: 0.0 }))
        .unwrap();
    h.effect = h.mixer.effect_handle(BusId(0), 0).unwrap();
    assert!(definition(&h, pan).is_ok());
    h.sample();
    remove_effect(&mut h).unwrap();
    assert_retired(&mut h, pan);
    h.sample();
}

#[test]
fn effect_modulation_lifetime_failed_removal_preserves_binding_and_phase() {
    for bus in [false, true] {
        let mut h = Harness::gain(bus);
        let handle = install(
            &mut h,
            0,
            Modulator::effect_parameter(
                0,
                DspEffectKind::Gain,
                0,
                8.0,
                ModulatorSource::Lfo {
                    waveform: LfoWaveform::Saw,
                    frequency_hz: 250.0,
                    phase: 0.0,
                    min: 0.0,
                    max: 1.0,
                },
            ),
        );
        assert!((h.sample() - 0.1 * db(3.0)).abs() < 1e-6);
        for _ in 0..32 {
            h.audio.set_volume(h.voice, 1.0, Fade::NONE).unwrap();
        }
        assert!(matches!(
            remove_effect(&mut h),
            Err(AudioError::CommandQueueFull)
        ));
        assert!(definition(&h, handle).is_ok());
        assert!((h.sample() - 0.1 * db(5.0)).abs() < 1e-6);
        remove_effect(&mut h).unwrap();
        assert_retired(&mut h, handle);
        assert!((h.sample() - 0.1).abs() < 1e-6);
    }
}

#[test]
#[cfg(feature = "convolution")]
fn effect_modulation_lifetime_impulse_reloads_preserve_handle_and_control_signal() {
    let impulse = AudioClip::buffered(Arc::from([1.0]), 1000, 1, 1, 0.001);
    for bus in [false, true] {
        let mut h = Harness::new(
            bus,
            DspEffectConfig::ConvolutionReverb {
                ir: String::new(),
                mix: 1.0,
                gain_db: 0.0,
            },
            &[0.1; 4],
            true,
        );
        let handle = install(
            &mut h,
            0,
            Modulator::effect_parameter(
                0,
                DspEffectKind::ConvolutionReverb,
                acacia_audio_effects::dsp::ConvolutionReverb::GAIN_DB,
                6.0,
                constant(1.0),
            ),
        );
        for _ in 0..2 {
            if bus {
                h.mixer.set_impulse_response(h.effect, &impulse)
            } else {
                h.audio.set_impulse_response(h.effect, &impulse)
            }
            .unwrap();
            assert!(definition(&h, handle).is_ok());
            let mut output = [0.0; 128];
            h.render(&mut output);
            assert!(
                (output[127] - 0.1 * db(6.0)).abs() < 1e-5,
                "{bus}: {}",
                output[127]
            );
        }
        remove_effect(&mut h).unwrap();
        assert_retired(&mut h, handle);
        h.sample();
    }
}
